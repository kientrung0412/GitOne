//! Thin layer over the `git` command line.
//!
//! Every operation shells out to `git`, which keeps behaviour identical to the
//! user's own git (hooks, credential helpers, config) on Windows and Linux.

use anyhow::{anyhow, bail, Context as _, Result};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const FS: char = '\u{1f}';
const RS: char = '\u{1e}';
/// Most changed files listed; a build output folder that is not ignored can otherwise
/// produce hundreds of thousands of untracked entries.
pub const STATUS_LIMIT: usize = 20_000;

#[derive(Clone, Debug)]
pub struct Repo {
    pub root: PathBuf,
    pub git_dir: PathBuf,
}

#[derive(Clone, Debug, Default)]
#[allow(dead_code)]
pub struct CommitInfo {
    pub hash: String,
    pub parents: Vec<String>,
    pub author: String,
    pub email: String,
    pub time: i64,
    pub subject: String,
    pub refs: Vec<RefLabel>,
}

impl CommitInfo {
    pub fn short(&self) -> &str {
        &self.hash[..self.hash.len().min(7)]
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RefKind {
    Head,
    Local,
    Remote,
    Tag,
}

#[derive(Clone, Debug)]
pub struct RefLabel {
    pub name: String,
    pub kind: RefKind,
}

#[derive(Clone, Debug, Default)]
pub struct BranchInfo {
    pub name: String,
    pub is_head: bool,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub time: i64,
}

#[derive(Clone, Debug, Default)]
pub struct Branches {
    pub local: Vec<BranchInfo>,
    pub remote: Vec<BranchInfo>,
    pub tags: Vec<String>,
    pub remotes: Vec<String>,
    /// Hash of every ref name and target: changes whenever any branch or tag moves.
    pub signature: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileStatus {
    Added,
    Modified,
    Deleted,
    Renamed,
    Copied,
    Untracked,
    Conflicted,
    TypeChanged,
    /// Deleted at one path and present, unversioned, at another: a move git
    /// does not see until both sides are staged (typical after `reset --mixed`).
    Moved,
}

impl FileStatus {
    pub fn letter(self) -> &'static str {
        match self {
            FileStatus::Added => "A",
            FileStatus::Modified => "M",
            FileStatus::Deleted => "D",
            FileStatus::Renamed => "R",
            FileStatus::Copied => "C",
            FileStatus::Untracked => "?",
            FileStatus::Conflicted => "U",
            FileStatus::TypeChanged => "T",
            FileStatus::Moved => "R",
        }
    }

    fn from_letter(c: char) -> Option<Self> {
        Some(match c {
            'A' => FileStatus::Added,
            'M' => FileStatus::Modified,
            'D' => FileStatus::Deleted,
            'R' => FileStatus::Renamed,
            'C' => FileStatus::Copied,
            'T' => FileStatus::TypeChanged,
            'U' => FileStatus::Conflicted,
            '?' => FileStatus::Untracked,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug)]
pub struct ChangedFile {
    pub path: String,
    pub old_path: Option<String>,
    pub status: FileStatus,
}

impl ChangedFile {
    /// An untracked folder listed as one entry (path ends with `/`).
    pub fn is_dir(&self) -> bool {
        self.path.ends_with('/')
    }
}

/// How `status` lists untracked files.
#[derive(Clone, Debug, Default)]
pub struct StatusOpts {
    /// One entry per untracked folder (`git status -unormal`) instead of one
    /// per file: much faster when build output or new trees are not ignored.
    pub group_untracked: bool,
    /// Grouped folders to list file by file anyway.
    pub expanded: Vec<String>,
    /// Let `git status` update the index (refreshed stat data, fsmonitor token,
    /// untracked cache). Background reads normally leave it untouched so they
    /// never hold `index.lock` while the user runs git.
    pub write_index: bool,
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct StashEntry {
    pub index: usize,
    pub reference: String,
    pub message: String,
    pub branch: String,
    pub time: i64,
    pub files: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpState {
    None,
    Merging,
    Rebasing,
    CherryPicking,
    Reverting,
}

impl OpState {
    pub fn label(self) -> &'static str {
        match self {
            OpState::None => "",
            OpState::Merging => "merging",
            OpState::Rebasing => "rebasing",
            OpState::CherryPicking => "cherry-picking",
            OpState::Reverting => "reverting",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct LogFilter {
    pub revision: Option<String>,
    pub author: Option<String>,
    pub since: Option<String>,
    pub path: Option<String>,
}

/// A running `git log` whose output is consumed on demand, so that the first rows of a
/// history with millions of commits appear immediately and memory grows only as the
/// user scrolls.
pub struct LogStream {
    child: std::process::Child,
    reader: std::io::BufReader<std::process::ChildStdout>,
    pub done: bool,
}

impl LogStream {
    pub fn next_batch(&mut self, n: usize) -> Vec<CommitInfo> {
        use std::io::BufRead;
        let mut out = Vec::with_capacity(n.min(8192));
        let mut buf = Vec::with_capacity(256);
        while out.len() < n && !self.done {
            buf.clear();
            match self.reader.read_until(RS as u8, &mut buf) {
                Ok(0) | Err(_) => {
                    self.done = true;
                    break;
                }
                Ok(_) => {}
            }
            let rec = String::from_utf8_lossy(&buf);
            let rec = rec.trim_start_matches('\n').trim_end_matches(RS);
            if let Some(c) = parse_log_record(rec) {
                out.push(c);
            }
        }
        out
    }
}

impl Drop for LogStream {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn parse_log_record(rec: &str) -> Option<CommitInfo> {
    let f: Vec<&str> = rec.split(FS).collect();
    if f.len() < 7 {
        return None;
    }
    Some(CommitInfo {
        hash: f[0].to_string(),
        parents: f[1].split_whitespace().map(String::from).collect(),
        author: f[2].to_string(),
        email: f[3].to_string(),
        time: f[4].parse().unwrap_or(0),
        subject: f[5].to_string(),
        refs: parse_refs(f[6]),
    })
}

pub struct GitOutput {
    pub ok: bool,
    pub stdout: String,
    pub stderr: String,
}

/// Build a `git` command that never opens a console window on Windows and never
/// blocks waiting for a terminal prompt.
pub fn git_command() -> Command {
    let mut cmd = Command::new("git");
    cmd.env("GIT_TERMINAL_PROMPT", "0")
        // Background reads (status, log) must not take index.lock and race with the user's git.
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("LC_ALL", "C")
        .env("LANG", "C")
        .stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Path lists longer than this (in bytes) go through a pathspec file.
const PATHSPEC_INLINE_MAX: usize = 6000;

/// Progress of the git command running in the background: a line such as
/// "Updating files:  45% (1234/2700)" and its fraction (when known).
pub static PROGRESS: std::sync::Mutex<Option<(String, Option<f32>)>> = std::sync::Mutex::new(None);

pub fn progress() -> Option<(String, Option<f32>)> {
    PROGRESS.lock().ok().and_then(|p| p.clone())
}

/// Names the current step of a multi-step operation ("Stashing local changes").
pub fn set_progress(step: impl Into<String>) {
    if let Ok(mut p) = PROGRESS.lock() {
        *p = Some((step.into(), None));
    }
}

pub fn clear_progress() {
    if let Ok(mut p) = PROGRESS.lock() {
        *p = None;
    }
}

/// "Receiving objects:  45% (450/1000), 1.2 MiB | 3 MiB/s" → fraction 0.45.
fn parse_progress(line: &str) -> Option<f32> {
    let pct = line.find('%')?;
    let digits: String = line[..pct]
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    let n: f32 = digits.chars().rev().collect::<String>().parse().ok()?;
    Some((n / 100.).clamp(0., 1.))
}

/// Runs a command, publishing its stderr progress lines in `PROGRESS`.
fn run_streaming(mut c: Command) -> Result<GitOutput> {
    use std::io::Read;
    c.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = c.spawn().context("failed to run git")?;
    let mut so = child.stdout.take().context("no stdout")?;
    let reader = std::thread::spawn(move || {
        let mut out = Vec::new();
        let _ = so.read_to_end(&mut out);
        out
    });
    let mut stderr_all = Vec::new();
    if let Some(mut se) = child.stderr.take() {
        let mut buf = [0u8; 4096];
        let mut line = Vec::new();
        loop {
            let n = match se.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            for &b in &buf[..n] {
                if b == b'\r' || b == b'\n' {
                    if !line.is_empty() {
                        let text = String::from_utf8_lossy(&line).trim().to_string();
                        let text = text.strip_prefix("remote: ").unwrap_or(&text).to_string();
                        if !text.is_empty() {
                            let frac = parse_progress(&text);
                            if let Ok(mut p) = PROGRESS.lock() {
                                *p = Some((text, frac));
                            }
                        }
                        // Keep only final lines (not every "\r" update) for error messages.
                        if b == b'\n' {
                            stderr_all.extend_from_slice(&line);
                            stderr_all.push(b'\n');
                        }
                        line.clear();
                    }
                } else {
                    line.push(b);
                }
            }
        }
        stderr_all.extend_from_slice(&line);
    }
    let status = child.wait()?;
    let stdout = reader.join().unwrap_or_default();
    clear_progress();
    Ok(GitOutput {
        ok: status.success(),
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
        stderr: String::from_utf8_lossy(&stderr_all).into_owned(),
    })
}

/// Quote a path for use inside a shell snippet that git hands to `sh`
/// (git for Windows ships its own sh, which understands forward slashes).
pub fn sh_quote_path(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    format!("'{}'", s.replace('\'', "'\\''"))
}

impl Repo {
    pub fn open(path: &Path) -> Result<Repo> {
        let out = git_command()
            .current_dir(path)
            .args(["rev-parse", "--show-toplevel", "--absolute-git-dir"])
            .output()
            .context("could not run git; is it installed and on PATH?")?;
        if !out.status.success() {
            bail!("{} is not a git repository", path.display());
        }
        let text = String::from_utf8_lossy(&out.stdout);
        let mut lines = text.lines();
        let root = lines
            .next()
            .ok_or_else(|| anyhow!("unexpected git output"))?;
        let git_dir = lines
            .next()
            .ok_or_else(|| anyhow!("unexpected git output"))?;
        Ok(Repo {
            root: PathBuf::from(root.trim()),
            git_dir: PathBuf::from(git_dir.trim()),
        })
    }

    pub fn name(&self) -> String {
        self.root
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| self.root.display().to_string())
    }

    pub fn cmd(&self) -> Command {
        let mut c = git_command();
        c.current_dir(&self.root)
            .arg("-c")
            .arg("core.quotepath=false")
            .arg("-c")
            .arg("color.ui=false");
        c
    }

    pub fn run_raw<I, S>(&self, args: I) -> Result<GitOutput>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<std::ffi::OsStr>,
    {
        self.run_with(args, &[])
    }

    pub fn run_with<I, S>(&self, args: I, env: &[(&str, String)]) -> Result<GitOutput>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<std::ffi::OsStr>,
    {
        let mut args: Vec<std::ffi::OsString> = args
            .into_iter()
            .map(|a| a.as_ref().to_os_string())
            .collect();
        let mut c = self.cmd();
        for (k, v) in env {
            c.env(k, v);
        }
        // Long-running commands report progress on stderr when asked to.
        let streaming = args.first().and_then(|a| a.to_str()).is_some_and(|a| {
            matches!(
                a,
                "checkout" | "switch" | "pull" | "fetch" | "push" | "clone"
            )
        });
        if streaming {
            args.insert(1, "--progress".into());
            c.args(&args);
            return run_streaming(c);
        }
        c.args(&args);
        let out = c.output().context("failed to run git")?;
        Ok(GitOutput {
            ok: out.status.success(),
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        })
    }

    /// Runs a command that takes a list of paths. Long lists go through
    /// `--pathspec-from-file`, which avoids the command line length limit
    /// (about 32 000 characters on Windows) when thousands of files are involved.
    /// Paths are always literal (no glob magic).
    pub fn run_paths(&self, base: &[&str], paths: &[String]) -> Result<String> {
        let env = [("GIT_LITERAL_PATHSPECS", "1".to_string())];
        let total: usize = paths.iter().map(|p| p.len() + 3).sum();
        if total < PATHSPEC_INLINE_MAX {
            let mut a: Vec<String> = base.iter().map(|s| s.to_string()).collect();
            a.push("--".into());
            a.extend(paths.iter().cloned());
            return self.run_env(&a, &env);
        }
        static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let file = self
            .git_dir
            .join(format!("GITONE_PATHSPEC_{}_{n}", std::process::id()));
        let mut data = Vec::with_capacity(total);
        for p in paths {
            data.extend_from_slice(p.as_bytes());
            data.push(0);
        }
        std::fs::write(&file, data)?;
        let mut a: Vec<String> = base.iter().map(|s| s.to_string()).collect();
        a.push(format!("--pathspec-from-file={}", file.to_string_lossy()));
        a.push("--pathspec-file-nul".into());
        let r = self.run_env(&a, &env);
        let _ = std::fs::remove_file(&file);
        r
    }

    /// Run git and return stdout, or an error carrying git's message.
    pub fn run<I, S>(&self, args: I) -> Result<String>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<std::ffi::OsStr>,
    {
        let out = self.run_raw(args)?;
        if out.ok {
            Ok(out.stdout)
        } else {
            Err(anyhow!(error_text(&out)))
        }
    }

    pub fn run_env<I, S>(&self, args: I, env: &[(&str, String)]) -> Result<String>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<std::ffi::OsStr>,
    {
        let out = self.run_with(args, env)?;
        if out.ok {
            Ok(out.stdout)
        } else {
            Err(anyhow!(error_text(&out)))
        }
    }

    // ----------------------------------------------------------------- state

    pub fn head_branch(&self) -> Option<String> {
        self.run(["symbolic-ref", "--quiet", "--short", "HEAD"])
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }

    pub fn head_hash(&self) -> Option<String> {
        self.run(["rev-parse", "--verify", "--quiet", "HEAD"])
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }

    pub fn op_state(&self) -> OpState {
        let g = &self.git_dir;
        if g.join("rebase-merge").exists() || g.join("rebase-apply").exists() {
            OpState::Rebasing
        } else if g.join("MERGE_HEAD").exists() {
            OpState::Merging
        } else if g.join("CHERRY_PICK_HEAD").exists() {
            OpState::CherryPicking
        } else if g.join("REVERT_HEAD").exists() {
            OpState::Reverting
        } else {
            OpState::None
        }
    }

    /// Name of the branch being merged in, when a merge is in progress.
    pub fn merge_source(&self) -> Option<String> {
        let msg = std::fs::read_to_string(self.git_dir.join("MERGE_MSG")).ok()?;
        let first = msg.lines().next()?;
        let start = first.find('\'')? + 1;
        let end = first[start..].find('\'')? + start;
        Some(first[start..end].to_string())
    }

    pub fn rebase_onto(&self) -> Option<String> {
        for dir in ["rebase-merge", "rebase-apply"] {
            if let Ok(s) = std::fs::read_to_string(self.git_dir.join(dir).join("onto")) {
                let h = s.trim().to_string();
                let name = self
                    .run(["name-rev", "--name-only", "--exclude=refs/tags/*", &h])
                    .ok()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty() && s != "undefined");
                return Some(name.unwrap_or_else(|| h[..h.len().min(7)].to_string()));
            }
        }
        None
    }

    pub fn rebase_head_name(&self) -> Option<String> {
        for dir in ["rebase-merge", "rebase-apply"] {
            if let Ok(s) = std::fs::read_to_string(self.git_dir.join(dir).join("head-name")) {
                return Some(s.trim().trim_start_matches("refs/heads/").to_string());
            }
        }
        None
    }

    // ------------------------------------------------------------- branches

    pub fn branches(&self) -> Result<Branches> {
        let mut out = Branches::default();
        let text = self.run([
            "for-each-ref",
            "--format=%(HEAD)\u{1f}%(refname)\u{1f}%(refname:short)\u{1f}%(upstream:short)\u{1f}%(upstream:track,nobracket)\u{1f}%(creatordate:unix)\u{1f}%(objectname)",
            "refs/heads",
            "refs/remotes",
            "refs/tags",
        ])?;
        {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            for line in text.lines() {
                let f: Vec<&str> = line.split(FS).collect();
                if f.len() >= 7 {
                    (f[1], f[6]).hash(&mut h);
                }
            }
            out.signature = h.finish();
        }
        let mut tags: Vec<(i64, String)> = Vec::new();
        for line in text.lines() {
            let f: Vec<&str> = line.split(FS).collect();
            if f.len() < 6 {
                continue;
            }
            let full = f[1];
            let short = f[2].to_string();
            let time = f[5].trim().parse().unwrap_or(0);
            if full.starts_with("refs/heads/") {
                let (ahead, behind) = parse_track(f[4]);
                out.local.push(BranchInfo {
                    name: short,
                    is_head: f[0] == "*",
                    upstream: Some(f[3].to_string()).filter(|s| !s.is_empty()),
                    ahead,
                    behind,
                    time,
                });
            } else if full.starts_with("refs/remotes/") {
                if full.ends_with("/HEAD") {
                    continue;
                }
                out.remote.push(BranchInfo {
                    name: short,
                    time,
                    ..Default::default()
                });
            } else if full.starts_with("refs/tags/") {
                tags.push((time, short));
            }
        }
        // Newest first: AOSP-style projects carry thousands of release tags.
        tags.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
        out.tags = tags.into_iter().map(|(_, n)| n).collect();
        if let Ok(r) = self.run(["remote"]) {
            out.remotes = r
                .lines()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
        }
        Ok(out)
    }

    /// Branches recently checked out, most recent first (from the reflog).
    pub fn recent_branches(&self, limit: usize) -> Vec<String> {
        let text = self
            .run(["reflog", "show", "--format=%gs", "-n", "200", "HEAD"])
            .unwrap_or_default();
        let mut out: Vec<String> = Vec::new();
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("checkout: moving from ") {
                if let Some((from, _to)) = rest.split_once(" to ") {
                    let from = from.trim().to_string();
                    if !out.contains(&from) && from.len() < 100 && !looks_like_hash(&from) {
                        out.push(from);
                    }
                }
            }
            if out.len() >= limit + 1 {
                break;
            }
        }
        out
    }

    // ------------------------------------------------------------------ log

    /// Number of objects in the repository (from pack indexes; instant).
    pub fn object_count(&self) -> u64 {
        let text = self.run(["count-objects", "-v"]).unwrap_or_default();
        text.lines()
            .filter_map(|l| l.split_once(": "))
            .filter(|(k, _)| *k == "count" || *k == "in-pack")
            .filter_map(|(_, v)| v.trim().parse::<u64>().ok())
            .sum()
    }

    pub fn has_commit_graph(&self) -> bool {
        let info = self
            .run(["rev-parse", "--git-path", "objects/info"])
            .map(|s| {
                let p = PathBuf::from(s.trim());
                if p.is_absolute() {
                    p
                } else {
                    self.root.join(p)
                }
            })
            .unwrap_or_else(|_| self.git_dir.join("objects").join("info"));
        info.join("commit-graph").exists()
            || info
                .join("commit-graphs")
                .join("commit-graph-chain")
                .exists()
    }

    /// Start streaming the log; commits are read in batches with `LogStream::next_batch`.
    pub fn log_stream(&self, filter: &LogFilter, ordered: bool) -> Result<LogStream> {
        let mut args: Vec<String> = vec!["log".into()];
        if ordered {
            // Children before parents; cheap only with a commit-graph.
            args.push("--date-order".into());
        }
        args.push("--decorate=full".into());
        args.push(format!(
            "--format=%H{FS}%P{FS}%an{FS}%ae{FS}%at{FS}%s{FS}%D{RS}"
        ));
        match &filter.revision {
            Some(r) => args.push(r.clone()),
            None => {
                args.push("--branches".into());
                args.push("--remotes".into());
                args.push("--tags".into());
                args.push("HEAD".into());
            }
        }
        if let Some(a) = &filter.author {
            args.push(format!("--author={a}"));
        }
        if let Some(s) = &filter.since {
            args.push(format!("--since={s}"));
        }
        args.push("--".into());
        if let Some(p) = &filter.path {
            args.push(p.clone());
        }
        let mut child = self
            .cmd()
            .args(&args)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .context("failed to run git log")?;
        let stdout = child.stdout.take().ok_or_else(|| anyhow!("no stdout"))?;
        Ok(LogStream {
            child,
            reader: std::io::BufReader::with_capacity(1 << 16, stdout),
            done: false,
        })
    }

    pub fn authors(&self) -> Vec<String> {
        let text = self
            .run(["log", "--all", "-n", "2000", "--format=%an"])
            .unwrap_or_default();
        let mut counts: HashMap<String, usize> = HashMap::new();
        for l in text.lines() {
            *counts.entry(l.to_string()).or_default() += 1;
        }
        let mut v: Vec<(String, usize)> = counts.into_iter().collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        v.into_iter().map(|(a, _)| a).take(30).collect()
    }

    pub fn commit_message(&self, rev: &str) -> Result<String> {
        Ok(self
            .run(["log", "-1", "--format=%B", rev])?
            .trim_end()
            .to_string())
    }

    pub fn commit_files(&self, rev: &str) -> Result<Vec<ChangedFile>> {
        let text = self.run([
            "show",
            "--format=",
            "--name-status",
            "-z",
            "-M",
            "--first-parent",
            "-m",
            rev,
        ])?;
        Ok(parse_name_status_z(&text))
    }

    pub fn branches_containing(&self, rev: &str) -> Vec<String> {
        self.run(["branch", "--contains", rev, "--format=%(refname:short)"])
            .unwrap_or_default()
            .lines()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect()
    }

    // --------------------------------------------------------------- status

    pub fn status(&self) -> Result<Vec<ChangedFile>> {
        self.status_with(&StatusOpts::default())
    }

    pub fn status_with(&self, opts: &StatusOpts) -> Result<Vec<ChangedFile>> {
        let mode = if opts.group_untracked {
            "-unormal"
        } else {
            "-uall"
        };
        let locks = if opts.write_index { "1" } else { "0" };
        let text = self.run_env(
            ["status", "--porcelain=v1", "-z", mode],
            &[("GIT_OPTIONAL_LOCKS", locks.to_string())],
        )?;
        let mut out = Vec::new();
        let mut parts = text.split('\0');
        while let Some(entry) = parts.next() {
            if out.len() >= STATUS_LIMIT {
                break;
            }
            if entry.len() < 4 {
                continue;
            }
            let x = entry.as_bytes()[0] as char;
            let y = entry.as_bytes()[1] as char;
            let path = entry[3..].to_string();
            let status = if x == '?' {
                FileStatus::Untracked
            } else if x == 'U' || y == 'U' || (x == 'A' && y == 'A') || (x == 'D' && y == 'D') {
                FileStatus::Conflicted
            } else if x == 'R' || y == 'R' {
                FileStatus::Renamed
            } else if x == 'A' {
                FileStatus::Added
            } else if x == 'D' || y == 'D' {
                FileStatus::Deleted
            } else {
                FileStatus::Modified
            };
            let old_path = if x == 'R' || x == 'C' {
                parts.next().map(String::from)
            } else {
                None
            };
            out.push(ChangedFile {
                path,
                old_path,
                status,
            });
        }
        if opts.group_untracked && !opts.expanded.is_empty() {
            self.expand_untracked(&mut out, &opts.expanded);
        }
        self.pair_moves(&mut out);
        Ok(out)
    }

    /// Replaces grouped untracked folders in `expanded` with their files.
    fn expand_untracked(&self, files: &mut Vec<ChangedFile>, expanded: &[String]) {
        let want: Vec<&String> = files
            .iter()
            .filter(|f| {
                f.is_dir()
                    && expanded
                        .iter()
                        .any(|e| f.path.starts_with(e.as_str()) || e.starts_with(f.path.as_str()))
            })
            .map(|f| &f.path)
            .collect();
        if want.is_empty() {
            return;
        }
        let dirs: Vec<String> = want.into_iter().cloned().collect();
        let listed = self
            .run_paths(&["ls-files", "--others", "--exclude-standard", "-z"], &dirs)
            .unwrap_or_default();
        files.retain(|f| !dirs.contains(&f.path));
        for p in listed
            .split('\0')
            .filter(|p| !p.is_empty())
            .take(STATUS_LIMIT)
        {
            files.push(ChangedFile {
                path: p.to_string(),
                old_path: None,
                status: FileStatus::Untracked,
            });
        }
    }

    /// Files inside an untracked folder (for its preview).
    pub fn untracked_files_in(&self, dir: &str, max: usize) -> (Vec<String>, bool) {
        let listed = self
            .run_paths(
                &["ls-files", "--others", "--exclude-standard", "-z"],
                &[dir.to_string()],
            )
            .unwrap_or_default();
        let mut all = listed.split('\0').filter(|p| !p.is_empty());
        let v: Vec<String> = all.by_ref().take(max).map(String::from).collect();
        let more = all.next().is_some();
        (v, more)
    }

    /// Whether git's built-in file system monitor works here (Windows and macOS,
    /// git 2.36+). `None` when git did not answer.
    pub fn fsmonitor_supported(&self) -> bool {
        match self.run_raw(["fsmonitor--daemon", "status"]) {
            Ok(o) => {
                let e = o.stderr.to_lowercase();
                !(e.contains("not supported")
                    || e.contains("not a git command")
                    || e.contains("unknown"))
            }
            Err(_) => false,
        }
    }

    /// Time a `git status`, with untracked files listed one by one or by folder.
    pub fn time_status(&self, group_untracked: bool) -> Option<u128> {
        let start = std::time::Instant::now();
        let mode = if group_untracked { "-unormal" } else { "-uall" };
        let out = self
            .run_raw(["status", "--porcelain=v1", "-z", mode])
            .ok()?;
        out.ok.then(|| start.elapsed().as_millis())
    }

    /// Turns one of the speed-up settings on or off for this repository.
    pub fn set_perf(&self, key: &str, on: bool) -> Result<String> {
        match key {
            "core.fsmonitor" if self.fsmonitor_supported() => {
                self.run([
                    "config",
                    "core.fsmonitor",
                    if on { "true" } else { "false" },
                ])?;
                let _ = self.run_raw(["fsmonitor--daemon", if on { "start" } else { "stop" }]);
            }
            // No built-in monitor (Linux): GitOne answers git's hook from Watchman.
            "core.fsmonitor" => {
                if on {
                    if crate::fsmonitor::watchman_version().is_none() {
                        bail!("Watchman is not installed (e.g. sudo apt install watchman)");
                    }
                    let hook = crate::fsmonitor::hook_command()
                        .ok_or_else(|| anyhow!("cannot find the GitOne executable"))?;
                    crate::fsmonitor::watch(&self.root).map_err(|e| anyhow!("watchman: {e}"))?;
                    self.run(["config", "core.fsmonitor", &hook])?;
                    // Prime the index with a first token (git scans once).
                    let _ = self.run_with(
                        ["status", "--porcelain", "-uno"],
                        &[("GIT_OPTIONAL_LOCKS", "1".into())],
                    );
                } else {
                    let _ = self.run_raw(["config", "--unset", "core.fsmonitor"]);
                    let _ = self.run_raw(["update-index", "--no-fsmonitor"]);
                    crate::fsmonitor::unwatch(&self.root);
                }
            }
            "core.untrackedCache" => {
                self.run([
                    "config",
                    "core.untrackedCache",
                    if on { "true" } else { "false" },
                ])?;
                self.run([
                    "update-index",
                    if on {
                        "--untracked-cache"
                    } else {
                        "--no-untracked-cache"
                    },
                ])?;
            }
            "feature.manyFiles" => {
                self.run([
                    "config",
                    "feature.manyFiles",
                    if on { "true" } else { "false" },
                ])?;
                // Version 4 compresses paths: a smaller index is faster to read and write.
                self.run([
                    "update-index",
                    "--index-version",
                    if on { "4" } else { "2" },
                ])?;
                if on {
                    let _ = self.run(["update-index", "--untracked-cache"]);
                }
            }
            _ => bail!("unknown setting {key}"),
        }
        Ok(String::new())
    }

    /// Points a GitOne fsmonitor hook whose executable is gone (GitOne moved
    /// or was updated to another path) at this executable. Returns whether it did.
    pub fn repair_fsmonitor_hook(&self) -> bool {
        let value = self
            .run(["config", "--local", "--get", "core.fsmonitor"])
            .unwrap_or_default();
        if crate::fsmonitor::mode(Some(value.trim()))
            != (crate::fsmonitor::Mode::GitOne { exe_exists: false })
        {
            return false;
        }
        match crate::fsmonitor::hook_command() {
            Some(hook) => self.run(["config", "core.fsmonitor", &hook]).is_ok(),
            None => false,
        }
    }

    /// Whether a speed-up that lives in the index (fsmonitor token, untracked
    /// cache) is on: then `git status` should write the index now and then.
    pub fn index_speedups(&self) -> bool {
        self.run_raw([
            "config",
            "--get-regexp",
            r"^(core\.fsmonitor|core\.untrackedcache|feature\.manyfiles)$",
        ])
        .map(|o| {
            o.stdout.lines().any(|l| {
                let v = l
                    .split_once(' ')
                    .map(|x| x.1.trim().to_lowercase())
                    .unwrap_or_default();
                !v.is_empty() && v != "false" && v != "no" && v != "off" && v != "0"
            })
        })
        .unwrap_or(false)
    }

    /// Size of the index file: a cheap measure of how many files the repository tracks.
    pub fn index_size(&self) -> u64 {
        std::fs::metadata(self.git_dir.join("index"))
            .map(|m| m.len())
            .unwrap_or(0)
    }

    /// Joins a deleted file with an unversioned file of the same name and
    /// mostly the same content into one `Moved` entry.
    fn pair_moves(&self, files: &mut Vec<ChangedFile>) {
        const MAX_PAIRS: usize = 2000;
        const MAX_BYTES: u64 = 4 << 20;
        let base = |p: &str| p.rsplit('/').next().unwrap_or(p).to_string();
        let mut deleted: HashMap<String, Vec<usize>> = HashMap::new();
        let mut untracked: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, f) in files.iter().enumerate() {
            match f.status {
                FileStatus::Deleted => deleted.entry(base(&f.path)).or_default().push(i),
                FileStatus::Untracked if !f.is_dir() => {
                    untracked.entry(base(&f.path)).or_default().push(i)
                }
                _ => {}
            }
        }
        if deleted.is_empty() || untracked.is_empty() || self.head_hash().is_none() {
            return;
        }
        // Only unambiguous names: one deleted and one new file called the same.
        let mut pairs: Vec<(usize, usize)> = deleted
            .iter()
            .filter(|(_, d)| d.len() == 1)
            .filter_map(|(name, d)| {
                untracked
                    .get(name)
                    .filter(|u| u.len() == 1)
                    .map(|u| (d[0], u[0]))
            })
            .collect();
        pairs.sort_unstable();
        pairs.truncate(MAX_PAIRS);
        pairs.retain(|(_, n)| {
            std::fs::metadata(self.root.join(&files[*n].path))
                .map(|m| m.len() <= MAX_BYTES)
                .unwrap_or(false)
        });
        if pairs.is_empty() {
            return;
        }
        let specs: Vec<String> = pairs
            .iter()
            .map(|(d, _)| format!("HEAD:{}", files[*d].path))
            .collect();
        let blobs = self.cat_files(&specs);
        let mut gone = std::collections::HashSet::new();
        for ((d, n), old) in pairs.into_iter().zip(blobs) {
            let Some(old) = old else { continue };
            if old.len() as u64 > MAX_BYTES {
                continue;
            }
            let Ok(new) = std::fs::read(self.root.join(&files[n].path)) else {
                continue;
            };
            if similar_content(&old, &new) {
                let new_path = files[n].path.clone();
                let old_path = files[d].path.clone();
                files[d] = ChangedFile {
                    path: new_path,
                    old_path: Some(old_path),
                    status: FileStatus::Moved,
                };
                gone.insert(n);
            }
        }
        if !gone.is_empty() {
            let mut i = 0;
            files.retain(|_| {
                let keep = !gone.contains(&i);
                i += 1;
                keep
            });
        }
    }

    /// Contents of several objects (`rev:path` specs) through one `git cat-file --batch`.
    pub fn cat_files(&self, specs: &[String]) -> Vec<Option<Vec<u8>>> {
        use std::io::{Read, Write};
        let none = || specs.iter().map(|_| None).collect();
        let mut c = self.cmd();
        c.args(["cat-file", "--batch"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null());
        let Ok(mut child) = c.spawn() else {
            return none();
        };
        let input: String = specs
            .iter()
            .map(|s| format!("{}\n", s.replace('\n', " ")))
            .collect();
        let Some(mut stdin) = child.stdin.take() else {
            return none();
        };
        let writer = std::thread::spawn(move || {
            let _ = stdin.write_all(input.as_bytes());
        });
        let mut out = Vec::new();
        if let Some(mut so) = child.stdout.take() {
            let _ = so.read_to_end(&mut out);
        }
        let _ = writer.join();
        let _ = child.wait();
        let mut res = Vec::with_capacity(specs.len());
        let mut pos = 0;
        for _ in specs {
            let Some(nl) = out[pos.min(out.len())..].iter().position(|b| *b == b'\n') else {
                res.push(None);
                continue;
            };
            let header = String::from_utf8_lossy(&out[pos..pos + nl]).to_string();
            pos += nl + 1;
            let size = header
                .rsplit(' ')
                .next()
                .and_then(|n| n.parse::<usize>().ok());
            match size {
                Some(size)
                    if !header.ends_with(" missing")
                        && !header.ends_with(" ambiguous")
                        && pos + size <= out.len() =>
                {
                    res.push(Some(out[pos..pos + size].to_vec()));
                    pos += size + 1;
                }
                _ => res.push(None),
            }
        }
        res
    }

    pub fn conflicted_files(&self) -> Vec<String> {
        self.run(["diff", "--name-only", "--diff-filter=U", "-z"])
            .unwrap_or_default()
            .split('\0')
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect()
    }

    // ----------------------------------------------------------------- diff

    /// Full-context diff of one working-tree file against HEAD.
    pub fn working_diff(&self, file: &ChangedFile, ignore_ws: bool) -> Result<String> {
        if file.status == FileStatus::Moved {
            return self.moved_diff(file, ignore_ws);
        }
        if file.is_dir() {
            let (names, more) = self.untracked_files_in(&file.path, 5000);
            let mut text = format!(
                "# Untracked folder: {} file{}{}\n",
                names.len(),
                if names.len() == 1 { "" } else { "s" },
                if more { " shown (more not listed)" } else { "" }
            );
            text.push_str("# Use the list button on its row to choose files one by one.\n\n");
            for n in names {
                text.push_str(&n);
                text.push('\n');
            }
            return Ok(synthetic_added_diff(&file.path, &text));
        }
        if file.status == FileStatus::Untracked {
            let full = self.root.join(&file.path);
            let content = read_text_lossy(&full)?;
            return Ok(synthetic_added_diff(&file.path, &content));
        }
        let mut args: Vec<String> = vec!["diff".into(), "--no-ext-diff".into(), "-U100000".into()];
        if ignore_ws {
            args.push("-w".into());
        }
        if self.head_hash().is_some() {
            args.push("HEAD".into());
        } else {
            args.push("--cached".into());
        }
        args.push("--".into());
        if let Some(old) = &file.old_path {
            args.push(old.clone());
        }
        args.push(file.path.clone());
        self.run(&args)
    }

    /// Diff of an unstaged move: the old path in HEAD against the new file.
    fn moved_diff(&self, file: &ChangedFile, ignore_ws: bool) -> Result<String> {
        let old_path = file.old_path.clone().unwrap_or_default();
        let old = self
            .cat_files(&[format!("HEAD:{old_path}")])
            .pop()
            .flatten()
            .unwrap_or_default();
        let new_full = self.root.join(&file.path);
        let new = std::fs::read(&new_full)?;
        if normalize_eol(&old) == normalize_eol(&new) {
            return Ok(synthetic_same_diff(
                &old_path,
                &file.path,
                &String::from_utf8_lossy(&new),
            ));
        }
        let tmp = self.git_dir.join("GITONE_MOVED_OLD");
        std::fs::write(&tmp, &old)?;
        let mut args: Vec<String> = vec![
            "diff".into(),
            "--no-index".into(),
            "--no-ext-diff".into(),
            "-U100000".into(),
        ];
        if ignore_ws {
            args.push("-w".into());
        }
        args.push("--".into());
        args.push(tmp.to_string_lossy().to_string());
        args.push(new_full.to_string_lossy().to_string());
        let out = self.run_raw(&args);
        let _ = std::fs::remove_file(&tmp);
        // `diff --no-index` exits with 1 when the files differ.
        Ok(out?.stdout)
    }

    pub fn diff_revs(
        &self,
        from: &str,
        to: Option<&str>,
        path: &str,
        ignore_ws: bool,
    ) -> Result<String> {
        let mut args: Vec<String> = vec![
            "diff".into(),
            "--no-ext-diff".into(),
            "-U100000".into(),
            "-M".into(),
        ];
        if ignore_ws {
            args.push("-w".into());
        }
        args.push(from.into());
        if let Some(t) = to {
            args.push(t.into());
        }
        args.push("--".into());
        args.push(path.into());
        self.run(&args)
    }

    pub fn diff_names(&self, from: &str, to: Option<&str>) -> Result<Vec<ChangedFile>> {
        let mut args: Vec<String> = vec![
            "diff".into(),
            "--name-status".into(),
            "-z".into(),
            "-M".into(),
            from.into(),
        ];
        if let Some(t) = to {
            args.push(t.into());
        }
        Ok(parse_name_status_z(&self.run(&args)?))
    }

    /// Diff of one file in a commit against its first parent.
    pub fn commit_file_diff(&self, rev: &str, path: &str, ignore_ws: bool) -> Result<String> {
        let parent = format!("{rev}^");
        let has_parent = self
            .run(["rev-parse", "--verify", "--quiet", &parent])
            .is_ok();
        if has_parent {
            self.diff_revs(&parent, Some(rev), path, ignore_ws)
        } else {
            let content = self
                .run(["show", &format!("{rev}:{path}")])
                .unwrap_or_default();
            Ok(synthetic_added_diff(path, &content))
        }
    }

    // -------------------------------------------------------------- commits

    pub fn commit(&self, message: &str, paths: &[String], amend: bool) -> Result<String> {
        if !paths.is_empty() {
            self.run_paths(&["add", "-A"], paths)?;
        }
        let msg_file = self.git_dir.join("GITONE_COMMIT_MSG");
        std::fs::write(&msg_file, message)?;
        let mut args: Vec<String> = vec![
            "commit".into(),
            "-F".into(),
            msg_file.to_string_lossy().into(),
        ];
        if amend {
            args.push("--amend".into());
        }
        // In the middle of a merge git refuses a partial commit; commit everything staged.
        let r = if !paths.is_empty() && self.op_state() == OpState::None {
            let base: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
            self.run_paths(&base, paths)
        } else {
            self.run(&args)
        };
        let _ = std::fs::remove_file(&msg_file);
        r
    }

    pub fn discard(&self, files: &[ChangedFile]) -> Result<()> {
        let tracked: Vec<String> = files
            .iter()
            .filter(|f| f.status != FileStatus::Untracked && f.status != FileStatus::Added)
            .flat_map(|f| {
                // An unstaged move: only the old path is known to git.
                let new = (f.status != FileStatus::Moved).then(|| f.path.clone());
                new.into_iter().chain(f.old_path.clone())
            })
            .collect();
        let added: Vec<String> = files
            .iter()
            .filter(|f| f.status == FileStatus::Added)
            .map(|f| f.path.clone())
            .collect();
        if !added.is_empty() {
            self.run_paths(&["rm", "--cached", "-q", "-r"], &added)?;
        }
        if !tracked.is_empty() {
            self.run_paths(
                &["restore", "--staged", "--worktree", "--source=HEAD"],
                &tracked,
            )?;
        }
        for f in files {
            if matches!(
                f.status,
                FileStatus::Untracked | FileStatus::Added | FileStatus::Moved
            ) {
                let p = self.root.join(&f.path);
                if f.is_dir() {
                    let _ = std::fs::remove_dir_all(p);
                } else {
                    let _ = std::fs::remove_file(p);
                }
            }
        }
        Ok(())
    }

    // ---------------------------------------------------------------- stash

    pub fn stashes(&self) -> Vec<StashEntry> {
        let text = self
            .run(["stash", "list", &format!("--format=%gd{FS}%gs{FS}%ct")])
            .unwrap_or_default();
        let mut out = Vec::new();
        for (i, line) in text.lines().enumerate() {
            let f: Vec<&str> = line.split(FS).collect();
            if f.len() < 3 {
                continue;
            }
            let (branch, message) = parse_stash_subject(f[1]);
            out.push(StashEntry {
                index: i,
                reference: f[0].to_string(),
                message,
                branch,
                time: f[2].parse().unwrap_or(0),
                files: 0,
            });
        }
        out
    }

    pub fn stash_files(&self, reference: &str) -> Vec<ChangedFile> {
        let mut files = parse_name_status_z(
            &self
                .run(["stash", "show", "--name-status", "-z", reference])
                .unwrap_or_default(),
        );
        let untracked_ref = format!("{reference}^3");
        if self
            .run(["rev-parse", "--verify", "--quiet", &untracked_ref])
            .is_ok()
        {
            let text = self
                .run(["ls-tree", "-r", "-z", "--name-only", &untracked_ref])
                .unwrap_or_default();
            for p in text.split('\0').filter(|s| !s.is_empty()) {
                files.push(ChangedFile {
                    path: p.to_string(),
                    old_path: None,
                    status: FileStatus::Untracked,
                });
            }
        }
        files
    }

    pub fn stash_file_diff(
        &self,
        reference: &str,
        file: &ChangedFile,
        ignore_ws: bool,
    ) -> Result<String> {
        if file.status == FileStatus::Untracked {
            let content = self.run(["show", &format!("{reference}^3:{}", file.path)])?;
            return Ok(synthetic_added_diff(&file.path, &content));
        }
        self.diff_revs(
            &format!("{reference}^1"),
            Some(reference),
            &file.path,
            ignore_ws,
        )
    }

    pub fn stash_push(&self, message: &str, keep_index: bool, untracked: bool) -> Result<String> {
        let mut args: Vec<String> = vec!["stash".into(), "push".into()];
        if keep_index {
            args.push("--keep-index".into());
        }
        if untracked {
            args.push("--include-untracked".into());
        }
        if !message.trim().is_empty() {
            args.push("-m".into());
            args.push(message.trim().into());
        }
        self.run(&args)
    }

    // ------------------------------------------------------------ rebasing

    pub fn merge_base(&self, a: &str, b: &str) -> Option<String> {
        self.run(["merge-base", a, b])
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }

    pub fn rev_parse(&self, rev: &str) -> Option<String> {
        self.run([
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{rev}^{{commit}}"),
        ])
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    }

    pub fn commits_between(&self, base: &str, tip: &str) -> Result<Vec<CommitInfo>> {
        let text = self.run([
            "log",
            "--reverse",
            "--no-merges",
            &format!("--format=%H{FS}%P{FS}%an{FS}%ae{FS}%at{FS}%s{RS}"),
            &format!("{base}..{tip}"),
        ])?;
        let mut out = Vec::new();
        for rec in text.split(RS) {
            let rec = rec.trim_start_matches('\n');
            let f: Vec<&str> = rec.split(FS).collect();
            if f.len() < 6 {
                continue;
            }
            out.push(CommitInfo {
                hash: f[0].into(),
                parents: f[1].split_whitespace().map(String::from).collect(),
                author: f[2].into(),
                email: f[3].into(),
                time: f[4].parse().unwrap_or(0),
                subject: f[5].into(),
                refs: vec![],
            });
        }
        Ok(out)
    }

    /// Run `git rebase -i` with a todo list we wrote ourselves.
    ///
    /// The todo is handed over through GIT_SEQUENCE_EDITOR, which runs this very
    /// executable in `--sequence-editor` mode to copy the prepared file over git's.
    pub fn rebase_interactive(&self, onto: &str, upstream: &str, todo: &str) -> Result<String> {
        let todo_file = self.git_dir.join("GITONE_REBASE_TODO");
        std::fs::write(&todo_file, todo)?;
        let exe = std::env::current_exe()?;
        let editor = format!(
            "{} --sequence-editor {}",
            sh_quote_path(&exe),
            sh_quote_path(&todo_file)
        );
        // Uncommitted changes are stashed and restored around the rebase.
        let mut args: Vec<String> = vec!["rebase".into(), "-i".into(), "--autostash".into()];
        if onto != upstream {
            args.push("--onto".into());
            args.push(onto.into());
        }
        args.push(upstream.into());
        let r = self.run_env(
            &args,
            &[
                ("GIT_SEQUENCE_EDITOR", editor),
                ("GIT_EDITOR", "true".into()),
            ],
        );
        let _ = std::fs::remove_file(&todo_file);
        r
    }

    /// Orders commits reachable from HEAD oldest first, with the commits that
    /// follow the oldest one up to HEAD. Fails for commits not on the branch
    /// or when merges lie in between (a linear rebase would flatten them).
    fn linear_range(&self, hashes: &[String]) -> Result<(String, Vec<String>)> {
        if hashes.is_empty() {
            anyhow::bail!("No commits selected");
        }
        let mut with_depth = Vec::new();
        for h in hashes {
            let ok = self
                .run_raw(["merge-base", "--is-ancestor", h, "HEAD"])
                .map(|o| o.ok)
                .unwrap_or(false);
            if !ok {
                anyhow::bail!(
                    "{} is not on the current branch; only its own commits can be changed",
                    &h[..h.len().min(7)]
                );
            }
            let n: usize = self
                .run(["rev-list", "--count", &format!("{h}..HEAD")])?
                .trim()
                .parse()
                .unwrap_or(0);
            with_depth.push((n, h.clone()));
        }
        with_depth.sort_by(|a, b| b.0.cmp(&a.0));
        let oldest = with_depth[0].1.clone();
        let merges = self
            .run([
                "rev-list",
                "--count",
                "--merges",
                &format!("{oldest}..HEAD"),
            ])?
            .trim()
            .parse::<usize>()
            .unwrap_or(0);
        if merges > 0 {
            anyhow::bail!(
                "There are merge commits after {}; use Interactive Rebase instead",
                &oldest[..oldest.len().min(7)]
            );
        }
        if self
            .run_raw(["rev-parse", "-q", "--verify", &format!("{oldest}^2")])
            .map(|o| o.ok)
            .unwrap_or(false)
        {
            anyhow::bail!(
                "{} is a merge commit; use Interactive Rebase instead",
                &oldest[..oldest.len().min(7)]
            );
        }
        let mut seq = vec![oldest.clone()];
        seq.extend(
            self.commits_between(&oldest, "HEAD")?
                .into_iter()
                .map(|c| c.hash),
        );
        Ok((oldest, seq))
    }

    fn rebase_from(&self, oldest: &str, todo: &str) -> Result<String> {
        let parent = format!("{oldest}^");
        let upstream = if self.rev_parse(&parent).is_some() {
            parent
        } else {
            "--root".into()
        };
        self.rebase_interactive(&upstream, &upstream, todo)
    }

    /// Removes commits from the current branch, keeping the ones after them.
    pub fn drop_commits(&self, hashes: &[String]) -> Result<String> {
        let (oldest, seq) = self.linear_range(hashes)?;
        let drop: std::collections::HashSet<&str> = hashes.iter().map(|h| h.as_str()).collect();
        let mut todo = String::new();
        for h in &seq {
            if drop.contains(h.as_str()) {
                todo.push_str(&format!("drop {h}\n"));
            } else {
                todo.push_str(&format!("pick {h}\n"));
            }
        }
        if seq.iter().all(|h| drop.contains(h.as_str())) {
            // Everything after the parent goes: an empty todo would abort the rebase.
            todo.push_str("noop\n");
        }
        self.rebase_from(&oldest, &todo)
    }

    /// Melds consecutive commits of the current branch into the oldest one,
    /// keeping all their messages.
    pub fn squash_commits(&self, hashes: &[String]) -> Result<String> {
        if hashes.len() < 2 {
            anyhow::bail!("Select at least two commits to squash");
        }
        let (oldest, seq) = self.linear_range(hashes)?;
        let set: std::collections::HashSet<&str> = hashes.iter().map(|h| h.as_str()).collect();
        let last = seq
            .iter()
            .rposition(|h| set.contains(h.as_str()))
            .unwrap_or(0);
        if seq[..=last].iter().any(|h| !set.contains(h.as_str())) {
            anyhow::bail!("Only consecutive commits can be squashed");
        }
        let mut todo = String::new();
        for (i, h) in seq.iter().enumerate() {
            let verb = if i == 0 || i > last { "pick" } else { "squash" };
            todo.push_str(&format!("{verb} {h}\n"));
        }
        self.rebase_from(&oldest, &todo)
    }

    /// Change the message of any commit reachable from HEAD.
    pub fn reword(&self, hash: &str, message: &str) -> Result<String> {
        let head = self.head_hash().unwrap_or_default();
        let msg_file = self
            .git_dir
            .join(format!("GITONE_REWORD_{}", &hash[..hash.len().min(12)]));
        std::fs::write(&msg_file, message)?;
        let result = if head == hash {
            self.run([
                "commit",
                "--amend",
                "--allow-empty",
                "--only",
                "-F",
                &msg_file.to_string_lossy(),
            ])
        } else {
            let commits = self.commits_between(hash, "HEAD")?;
            let mut todo = String::new();
            todo.push_str(&format!("pick {hash}\n"));
            todo.push_str(&format!(
                "exec git commit --amend --allow-empty --only -F {}\n",
                sh_quote_path(&msg_file)
            ));
            for c in commits {
                todo.push_str(&format!("pick {}\n", c.hash));
            }
            let parent = format!("{hash}^");
            let upstream = if self.rev_parse(&parent).is_some() {
                parent
            } else {
                "--root".into()
            };
            let r = self.rebase_interactive(&upstream, &upstream, &todo);
            r
        };
        let _ = std::fs::remove_file(&msg_file);
        result
    }

    pub fn default_branch(&self, branches: &Branches) -> Option<String> {
        for cand in ["main", "master", "develop", "trunk"] {
            if branches.local.iter().any(|b| b.name == cand) {
                return Some(cand.to_string());
            }
        }
        for cand in ["origin/main", "origin/master"] {
            if branches.remote.iter().any(|b| b.name == cand) {
                return Some(cand.to_string());
            }
        }
        None
    }

    // ------------------------------------------------------------ conflicts

    pub fn conflict_stage(&self, stage: u8, path: &str) -> Option<String> {
        self.run(["show", &format!(":{stage}:{path}")]).ok()
    }
}

// ---------------------------------------------------------------- config

impl Repo {
    /// Entries of one config scope ("local", "global", "system") in file order.
    pub fn config_list(&self, scope: &str) -> Vec<(String, String)> {
        let out = self
            .run_raw(["config", &format!("--{scope}"), "--list", "-z"])
            .map(|o| o.stdout)
            .unwrap_or_default();
        out.split('\0')
            .filter(|e| !e.is_empty())
            .map(|e| match e.split_once('\n') {
                Some((k, v)) => (k.to_string(), v.to_string()),
                None => (e.to_string(), String::new()),
            })
            .collect()
    }

    pub fn config_set(&self, key: &str, value: &str) -> Result<String> {
        self.run(["config", "--local", key, value])
    }

    pub fn config_unset(&self, key: &str) -> Result<String> {
        let out = self.run_raw(["config", "--local", "--unset-all", key])?;
        // Exit code 5 means the key was not set: nothing to do.
        if out.ok || out.stderr.trim().is_empty() {
            Ok(String::new())
        } else {
            Err(anyhow!(error_text(&out)))
        }
    }

    pub fn remotes_with_urls(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        for line in self.run(["remote", "-v"]).unwrap_or_default().lines() {
            let mut it = line.split_whitespace();
            if let (Some(name), Some(url)) = (it.next(), it.next()) {
                if !out.iter().any(|(n, _)| n == name) {
                    out.push((name.to_string(), url.to_string()));
                }
            }
        }
        out
    }
}

// --------------------------------------------------------------------- shelf

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct ShelfMeta {
    pub id: String,
    pub message: String,
    pub branch: String,
    pub time: i64,
    pub files: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct ShelfEntry {
    pub meta: ShelfMeta,
    pub dir: PathBuf,
}

impl Repo {
    fn shelf_root(&self) -> PathBuf {
        self.git_dir.join("gitone").join("shelf")
    }

    pub fn shelves(&self) -> Vec<ShelfEntry> {
        let mut out = Vec::new();
        if let Ok(rd) = std::fs::read_dir(self.shelf_root()) {
            for e in rd.flatten() {
                let dir = e.path();
                if let Ok(text) = std::fs::read_to_string(dir.join("meta.json")) {
                    if let Ok(meta) = serde_json::from_str::<ShelfMeta>(&text) {
                        out.push(ShelfEntry { meta, dir });
                    }
                }
            }
        }
        out.sort_by(|a, b| b.meta.time.cmp(&a.meta.time));
        out
    }

    pub fn shelf_patch(&self, entry: &ShelfEntry) -> String {
        std::fs::read_to_string(entry.dir.join("changes.patch")).unwrap_or_default()
    }

    /// Save the changes of `files` (all changes when empty) as a patch, then revert them.
    pub fn shelve(&self, message: &str, files: &[ChangedFile]) -> Result<()> {
        let files: Vec<ChangedFile> = if files.is_empty() {
            self.status()?
        } else {
            files.to_vec()
        };
        if files.is_empty() {
            bail!("there are no local changes to shelve");
        }
        // Untracked files are made visible to `git diff` with an intent-to-add entry.
        let untracked: Vec<String> = files
            .iter()
            .filter(|f| f.status == FileStatus::Untracked)
            .map(|f| f.path.clone())
            .collect();
        if !untracked.is_empty() {
            let mut a: Vec<String> = vec!["add".into(), "-N".into(), "--".into()];
            a.extend(untracked.iter().cloned());
            self.run(&a)?;
        }
        let mut args: Vec<String> = vec!["diff".into(), "--binary".into(), "--no-ext-diff".into()];
        if self.head_hash().is_some() {
            args.push("HEAD".into());
        } else {
            args.push("--cached".into());
        }
        args.push("--".into());
        for f in &files {
            if let Some(o) = &f.old_path {
                args.push(o.clone());
            }
            args.push(f.path.clone());
        }
        let patch = self.run(&args)?;
        if patch.trim().is_empty() {
            bail!("nothing to shelve");
        }
        let now = chrono::Local::now();
        let id = format!("{}", now.timestamp_millis());
        let dir = self.shelf_root().join(&id);
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join("changes.patch"), &patch)?;
        let meta = ShelfMeta {
            id,
            message: if message.trim().is_empty() {
                format!("Shelved changes ({} files)", files.len())
            } else {
                message.trim().to_string()
            },
            branch: self.head_branch().unwrap_or_else(|| "HEAD".into()),
            time: now.timestamp(),
            files: files.iter().map(|f| f.path.clone()).collect(),
        };
        std::fs::write(dir.join("meta.json"), serde_json::to_string_pretty(&meta)?)?;
        self.discard(
            &files
                .iter()
                .map(|f| {
                    let mut f = f.clone();
                    if f.status == FileStatus::Untracked {
                        f.status = FileStatus::Added; // intent-to-add entry must be dropped too
                    }
                    f
                })
                .collect::<Vec<_>>(),
        )?;
        Ok(())
    }

    pub fn unshelve(&self, entry: &ShelfEntry, remove: bool) -> Result<()> {
        let patch = entry.dir.join("changes.patch");
        let out = self.run_raw([
            "apply",
            "--3way",
            "--whitespace=nowarn",
            &patch.to_string_lossy(),
        ])?;
        if !out.ok {
            let out2 = self.run_raw(["apply", "--whitespace=nowarn", &patch.to_string_lossy()])?;
            if !out2.ok {
                bail!(error_text(&out));
            }
        }
        // `apply --3way` stages the result; leave the changes unstaged like a normal edit.
        let _ = self.run(["reset", "-q"]);
        if remove {
            std::fs::remove_dir_all(&entry.dir)?;
        }
        Ok(())
    }

    pub fn delete_shelf(&self, entry: &ShelfEntry) -> Result<()> {
        std::fs::remove_dir_all(&entry.dir)?;
        Ok(())
    }
}

// ------------------------------------------------------------------ helpers

pub fn error_text(out: &GitOutput) -> String {
    let mut s = out.stderr.trim().to_string();
    if s.is_empty() {
        s = out.stdout.trim().to_string();
    }
    let lines: Vec<&str> = s.lines().filter(|l| !l.starts_with("hint:")).collect();
    let s = lines.join("\n");
    if s.is_empty() {
        "git command failed".into()
    } else {
        s
    }
}

fn looks_like_hash(s: &str) -> bool {
    s.len() >= 7 && s.chars().all(|c| c.is_ascii_hexdigit())
}

fn parse_track(s: &str) -> (u32, u32) {
    let mut ahead = 0;
    let mut behind = 0;
    for part in s.split(',') {
        let part = part.trim();
        if let Some(n) = part.strip_prefix("ahead ") {
            ahead = n.trim().parse().unwrap_or(0);
        } else if let Some(n) = part.strip_prefix("behind ") {
            behind = n.trim().parse().unwrap_or(0);
        }
    }
    (ahead, behind)
}

fn parse_refs(s: &str) -> Vec<RefLabel> {
    let mut out = Vec::new();
    for part in s.split(", ") {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        if let Some(rest) = part.strip_prefix("HEAD -> ") {
            out.push(RefLabel {
                name: rest.trim_start_matches("refs/heads/").to_string(),
                kind: RefKind::Head,
            });
        } else if part == "HEAD" {
            out.push(RefLabel {
                name: "HEAD".into(),
                kind: RefKind::Head,
            });
        } else if let Some(t) = part.strip_prefix("tag: ") {
            out.push(RefLabel {
                name: t.trim_start_matches("refs/tags/").to_string(),
                kind: RefKind::Tag,
            });
        } else if let Some(b) = part.strip_prefix("refs/heads/") {
            out.push(RefLabel {
                name: b.to_string(),
                kind: RefKind::Local,
            });
        } else if let Some(r) = part.strip_prefix("refs/remotes/") {
            if r.ends_with("/HEAD") {
                continue;
            }
            out.push(RefLabel {
                name: r.to_string(),
                kind: RefKind::Remote,
            });
        } else if part.starts_with("refs/stash") {
            continue;
        } else {
            out.push(RefLabel {
                name: part.to_string(),
                kind: RefKind::Local,
            });
        }
    }
    out
}

pub fn parse_name_status_z(text: &str) -> Vec<ChangedFile> {
    let mut out = Vec::new();
    let mut it = text.split('\0').filter(|s| !s.is_empty());
    while let Some(code) = it.next() {
        let c = code.chars().next().unwrap_or('M');
        let status = FileStatus::from_letter(c).unwrap_or(FileStatus::Modified);
        if matches!(status, FileStatus::Renamed | FileStatus::Copied) {
            let old = it.next().unwrap_or_default().to_string();
            let new = it.next().unwrap_or_default().to_string();
            out.push(ChangedFile {
                path: new,
                old_path: Some(old),
                status,
            });
        } else if let Some(p) = it.next() {
            if out.iter().any(|f: &ChangedFile| f.path == p) {
                continue;
            }
            out.push(ChangedFile {
                path: p.to_string(),
                old_path: None,
                status,
            });
        }
    }
    out
}

fn parse_stash_subject(s: &str) -> (String, String) {
    // "WIP on branch: abc123 subject" or "On branch: message"
    let body = s
        .strip_prefix("WIP on ")
        .or_else(|| s.strip_prefix("On "))
        .unwrap_or(s);
    if let Some((branch, msg)) = body.split_once(": ") {
        let msg = if s.starts_with("WIP on ") {
            format!(
                "WIP on {branch}: {}",
                msg.split_once(' ').map(|x| x.1).unwrap_or(msg)
            )
        } else {
            msg.to_string()
        };
        (branch.to_string(), msg)
    } else {
        (String::new(), s.to_string())
    }
}

pub fn read_text_lossy(path: &Path) -> Result<String> {
    let bytes = std::fs::read(path)?;
    if bytes.iter().take(8000).any(|b| *b == 0) {
        return Ok("(binary file)\n".into());
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn normalize_eol(b: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\r' && b.get(i + 1) == Some(&b'\n') {
            i += 1;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    out
}

/// True when `new` is mostly `old` (half or more of the lines in common).
pub fn similar_content(old: &[u8], new: &[u8]) -> bool {
    let (old, new) = (normalize_eol(old), normalize_eol(new));
    if old == new {
        return true;
    }
    if old.contains(&0) || new.contains(&0) {
        return false;
    }
    let mut counts: HashMap<&[u8], i32> = HashMap::new();
    let old_lines: Vec<&[u8]> = old.split(|b| *b == b'\n').collect();
    let new_lines: Vec<&[u8]> = new.split(|b| *b == b'\n').collect();
    for l in &old_lines {
        *counts.entry(l).or_default() += 1;
    }
    let mut common = 0;
    for l in &new_lines {
        if let Some(c) = counts.get_mut(l) {
            if *c > 0 {
                *c -= 1;
                common += 1;
            }
        }
    }
    common * 2 >= (old_lines.len() + new_lines.len()) / 2
}

/// A diff with every line unchanged, for a file that only moved.
pub fn synthetic_same_diff(old_path: &str, path: &str, content: &str) -> String {
    let lines: Vec<&str> = content.lines().collect();
    let mut s = format!("diff --git a/{old_path} b/{path}\nsimilarity index 100%\nrename from {old_path}\nrename to {path}\n");
    if lines.is_empty() {
        return s;
    }
    s.push_str(&format!(
        "--- a/{old_path}\n+++ b/{path}\n@@ -1,{n} +1,{n} @@\n",
        n = lines.len()
    ));
    for l in lines {
        s.push(' ');
        s.push_str(l);
        s.push('\n');
    }
    s
}

pub fn synthetic_added_diff(path: &str, content: &str) -> String {
    let lines: Vec<&str> = content.lines().collect();
    let mut s = format!(
        "diff --git a/{path} b/{path}\nnew file\n--- /dev/null\n+++ b/{path}\n@@ -0,0 +1,{} @@\n",
        lines.len()
    );
    for l in lines {
        s.push('+');
        s.push_str(l);
        s.push('\n');
    }
    s
}

/// Locate the user's settings directory.
pub fn config_dir() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("gitone")
}

#[cfg(test)]
mod move_tests {
    use super::*;

    #[test]
    fn progress_lines() {
        assert_eq!(
            parse_progress("Updating files:  45% (1234/2700)"),
            Some(0.45)
        );
        assert_eq!(
            parse_progress("Receiving objects: 100% (10/10), done."),
            Some(1.0)
        );
        assert_eq!(parse_progress("Enumerating objects: 5, done."), None);
    }

    #[test]
    fn many_paths_go_through_a_file() {
        let dir = std::env::temp_dir().join(format!("gitone-pathspec-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let g = |args: &[&str]| {
            let ok = git_command()
                .current_dir(&dir)
                .args(args)
                .status()
                .unwrap()
                .success();
            assert!(ok, "{args:?}");
        };
        g(&["init", "-q"]);
        let mut paths = Vec::new();
        for i in 0..400 {
            let p = format!("a-rather-long-directory-name/with-some-depth/file-number-{i}[x].txt");
            std::fs::create_dir_all(dir.join("a-rather-long-directory-name/with-some-depth"))
                .unwrap();
            std::fs::write(dir.join(&p), "x").unwrap();
            paths.push(p);
        }
        let repo = Repo::open(&dir).unwrap();
        repo.run_paths(&["add", "-A"], &paths).unwrap();
        let staged = repo.run(["diff", "--cached", "--name-only"]).unwrap();
        assert_eq!(staged.lines().count(), 400);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn similar_content_detects_moves() {
        assert!(similar_content(b"a\nb\nc\n", b"a\r\nb\r\nc\r\n"));
        assert!(similar_content(b"a\nb\nc\nd\n", b"a\nb\nc\nd\ne\n"));
        assert!(!similar_content(b"a\nb\nc\nd\n", b"w\nx\ny\nz\n"));
        assert!(!similar_content(b"a\0b", b"a\0c"));
    }
}

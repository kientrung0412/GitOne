//! File system monitor for git through Watchman, for systems where git has no
//! built-in monitor (Linux).
//!
//! git calls the hook set in `core.fsmonitor` as `<hook> 2 <token>` and expects
//! on stdout: a new token, a NUL, then the NUL-separated paths changed since
//! `<token>` (or `/` for "assume everything changed"). GitOne is its own hook:
//! `core.fsmonitor = '<path to gitone>' --fsmonitor-watchman`, so it needs no Perl
//! or extra script. When anything fails it exits non-zero and git falls back to
//! scanning the working tree, so a broken hook only costs speed.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{json, Value};

/// The command-line flag GitOne answers as a hook.
pub const HOOK_FLAG: &str = "--fsmonitor-watchman";

fn watchman() -> Command {
    let mut c = Command::new("watchman");
    c.stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c
}

/// Installed Watchman version, if any.
pub fn watchman_version() -> Option<String> {
    let out = watchman().arg("--version").output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
        .filter(|v| !v.is_empty())
}

/// Path as Watchman wants it (forward slashes on Windows too).
fn root_arg(root: &Path) -> String {
    root.to_string_lossy().replace('\\', "/")
}

fn run_json(args: &[&str]) -> Result<Value, String> {
    let out = watchman()
        .args(["--no-pretty"])
        .args(args)
        .output()
        .map_err(|e| format!("cannot run watchman: {e}"))?;
    let v: Value = serde_json::from_slice(&out.stdout).map_err(|_| {
        format!(
            "watchman returned: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )
    })?;
    match v.get("error").and_then(|e| e.as_str()) {
        Some(e) => Err(e.to_string()),
        None => Ok(v),
    }
}

/// Starts watching a working tree (idempotent).
pub fn watch(root: &Path) -> Result<(), String> {
    run_json(&["watch", &root_arg(root)]).map(|_| ())
}

/// Stops watching a working tree.
pub fn unwatch(root: &Path) {
    let _ = run_json(&["watch-del", &root_arg(root)]);
}

fn clock(root: &Path) -> Result<String, String> {
    let v = run_json(&["clock", &root_arg(root)])?;
    v.get("clock")
        .and_then(|c| c.as_str())
        .map(String::from)
        .ok_or_else(|| "watchman gave no clock".into())
}

/// Files changed since `token`: `(new token, paths)`, where `None` paths means
/// "everything" (fresh watch or unknown token).
fn query(root: &Path, token: &str) -> Result<(String, Option<Vec<String>>), String> {
    let mut spec = json!({
        "fields": ["name"],
        // Changes inside .git are git's own business.
        "expression": ["not", ["dirname", ".git"]],
    });
    // Tokens from Watchman are clocks ("c:…"); anything else means start over.
    if token.starts_with('c') {
        spec["since"] = json!(token);
    }
    let q = json!(["query", root_arg(root), spec]);
    let mut child = watchman()
        .args(["-j", "--no-pretty"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("cannot run watchman: {e}"))?;
    child
        .stdin
        .take()
        .ok_or("no stdin")?
        .write_all(q.to_string().as_bytes())
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    child
        .stdout
        .take()
        .ok_or("no stdout")?
        .read_to_end(&mut out)
        .map_err(|e| e.to_string())?;
    let _ = child.wait();
    let v: Value =
        serde_json::from_slice(&out).map_err(|_| "watchman returned no answer".to_string())?;
    if let Some(e) = v.get("error").and_then(|e| e.as_str()) {
        return Err(e.to_string());
    }
    let clock = v
        .get("clock")
        .and_then(|c| c.as_str())
        .ok_or("watchman gave no clock")?
        .to_string();
    if !token.starts_with('c') || v.get("is_fresh_instance").and_then(|f| f.as_bool()) == Some(true)
    {
        return Ok((clock, None));
    }
    let files = v
        .get("files")
        .and_then(|f| f.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|f| f.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    Ok((clock, Some(files)))
}

fn work_tree() -> Option<PathBuf> {
    let p = std::env::var_os("GIT_WORK_TREE")
        .map(PathBuf::from)
        .or_else(|| std::env::current_dir().ok())?;
    let p = std::fs::canonicalize(&p).unwrap_or(p);
    // `canonicalize` gives `\\?\C:\…` on Windows; Watchman wants `C:/…`.
    let s = p.to_string_lossy().to_string();
    Some(PathBuf::from(s.strip_prefix(r"\\?\").unwrap_or(&s)))
}

/// Answers git's fsmonitor hook call: `gitone --fsmonitor-watchman <version> <token>`.
/// Returns the process exit code.
pub fn hook_main(args: &[String]) -> i32 {
    let (version, token) = match args {
        [v, t, ..] => (v.as_str(), t.as_str()),
        [v] => (v.as_str(), ""),
        [] => ("", ""),
    };
    if version != "2" {
        eprintln!(
            "gitone: unsupported fsmonitor hook version '{version}', falling back to scanning"
        );
        return 1;
    }
    let Some(root) = work_tree() else {
        eprintln!("gitone: cannot find the working tree");
        return 1;
    };
    let result = match query(&root, token) {
        Err(e) if e.contains("not watched") || e.contains("unable to resolve root") => {
            // First use on this tree: start watching and report everything as
            // changed; git scans once and the next call is incremental.
            watch(&root).and_then(|_| clock(&root)).map(|c| (c, None))
        }
        r => r,
    };
    match result {
        Ok((clock, files)) => {
            let mut out = std::io::stdout().lock();
            let mut buf: Vec<u8> = Vec::new();
            buf.extend_from_slice(clock.as_bytes());
            buf.push(0);
            match files {
                None => buf.push(b'/'),
                Some(files) => {
                    for (i, f) in files.iter().enumerate() {
                        if i > 0 {
                            buf.push(0);
                        }
                        buf.extend_from_slice(f.as_bytes());
                    }
                }
            }
            if out.write_all(&buf).and_then(|_| out.flush()).is_err() {
                return 1;
            }
            0
        }
        Err(e) => {
            eprintln!("gitone: watchman: {e}; falling back to scanning");
            1
        }
    }
}

/// The `core.fsmonitor` value that makes git call this executable.
pub fn hook_command() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    let exe = std::fs::canonicalize(&exe).unwrap_or(exe);
    let s = exe.to_string_lossy().to_string();
    let s = s.strip_prefix(r"\\?\").unwrap_or(&s).to_string();
    Some(format!(
        "{} {HOOK_FLAG}",
        crate::git::sh_quote_path(Path::new(&s))
    ))
}

/// What `core.fsmonitor` is set to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mode {
    Off,
    /// git's own daemon (`true`).
    Builtin,
    /// GitOne's Watchman hook; `false` when the executable it names is gone.
    GitOne {
        exe_exists: bool,
    },
    /// Some other hook (e.g. git's Perl sample).
    OtherHook(String),
}

pub fn mode(value: Option<&str>) -> Mode {
    let Some(v) = value.map(str::trim).filter(|v| !v.is_empty()) else {
        return Mode::Off;
    };
    match v.to_lowercase().as_str() {
        "false" | "no" | "off" | "0" => return Mode::Off,
        "true" | "yes" | "on" | "1" => return Mode::Builtin,
        _ => {}
    }
    if v.contains(HOOK_FLAG) {
        let path = v
            .split(HOOK_FLAG)
            .next()
            .unwrap_or("")
            .trim()
            .trim_matches('\'')
            .trim_matches('"');
        return Mode::GitOne {
            exe_exists: Path::new(path).exists(),
        };
    }
    Mode::OtherHook(v.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes() {
        assert_eq!(mode(None), Mode::Off);
        assert_eq!(mode(Some("false")), Mode::Off);
        assert_eq!(mode(Some("true")), Mode::Builtin);
        assert_eq!(
            mode(Some("'/nope/gitone' --fsmonitor-watchman")),
            Mode::GitOne { exe_exists: false }
        );
        assert!(matches!(
            mode(Some(".git/hooks/fsmonitor-watchman")),
            Mode::OtherHook(_)
        ));
    }
}

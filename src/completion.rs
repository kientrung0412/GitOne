//! Word completion and spell checking for commit messages.
//!
//! Sources, best first: conventional-commit types (start of the subject line),
//! names and paths of changed files, words from the repository's recent commit
//! messages, a list of words common in commits, and an English dictionary.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::{Mutex, OnceLock};

const DICT_SRC: &str = include_str!("../assets/dict/en.txt");
const COMMIT_SRC: &str = include_str!("../assets/dict/commit.txt");

pub const COMMIT_TYPES: [(&str, &str); 11] = [
    ("feat", "a new feature"),
    ("fix", "a bug fix"),
    ("refactor", "neither fixes a bug nor adds a feature"),
    ("perf", "improves performance"),
    ("docs", "documentation only"),
    ("test", "adds or corrects tests"),
    ("build", "build system or dependencies"),
    ("ci", "CI configuration"),
    ("chore", "maintenance"),
    ("style", "formatting, no code change"),
    ("revert", "reverts a previous commit"),
];

struct Dict {
    /// Sorted, lowercase.
    words: Vec<String>,
    /// Commit vocabulary in rank order.
    common: Vec<&'static str>,
    common_set: HashSet<&'static str>,
}

fn dict() -> &'static Dict {
    static D: OnceLock<Dict> = OnceLock::new();
    D.get_or_init(|| {
        // Front-coded: first char is the shared prefix length (offset by '0').
        let mut words = Vec::with_capacity(280_000);
        let mut prev = String::new();
        for line in DICT_SRC.lines() {
            let mut chars = line.chars();
            let Some(n) = chars.next() else { continue };
            let n = (n as usize).saturating_sub(48).min(prev.len());
            let mut w = String::with_capacity(n + line.len());
            w.push_str(&prev[..n]);
            w.push_str(chars.as_str());
            prev = w.clone();
            words.push(w);
        }
        let common: Vec<&'static str> = COMMIT_SRC
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .collect();
        let common_set = common.iter().copied().collect();
        Dict {
            words,
            common,
            common_set,
        }
    })
}

/// Decodes the dictionary ahead of time so the first keystroke is instant.
pub fn preload() {
    std::thread::spawn(|| {
        dict();
    });
}

fn user_words() -> &'static Mutex<HashSet<String>> {
    static U: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    U.get_or_init(|| {
        let text = std::fs::read_to_string(user_dict_path()).unwrap_or_default();
        Mutex::new(
            text.lines()
                .map(|l| l.trim().to_lowercase())
                .filter(|l| !l.is_empty())
                .collect(),
        )
    })
}

fn user_dict_path() -> std::path::PathBuf {
    crate::git::config_dir().join("dictionary.txt")
}

/// Remembers a word so it is no longer flagged (saved in dictionary.txt next to settings.json).
pub fn learn(word: &str) {
    let mut set = user_words().lock().unwrap();
    if set.insert(word.to_lowercase()) {
        let mut v: Vec<&String> = set.iter().collect();
        v.sort();
        let text = v.into_iter().map(|w| format!("{w}\n")).collect::<String>();
        let path = user_dict_path();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, text);
    }
}

fn in_dict(w: &str) -> bool {
    let d = dict();
    d.common_set.contains(w)
        || d.words.binary_search_by(|x| x.as_str().cmp(w)).is_ok()
        || user_words().lock().map(|u| u.contains(w)).unwrap_or(false)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Type,
    File,
    Path,
    Snippet,
    History,
    Common,
    Word,
    Spelling,
    /// "Add to dictionary": inserts nothing.
    Learn,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Type => "type",
            Kind::File => "file",
            Kind::Path => "path",
            Kind::Snippet => "snippet",
            Kind::History => "history",
            Kind::Common => "word",
            Kind::Word => "dictionary",
            Kind::Spelling => "spelling",
            Kind::Learn => "",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Item {
    /// Shown in the list.
    pub label: String,
    /// Inserted in place of the word being typed.
    pub insert: String,
    pub kind: Kind,
    pub detail: Option<String>,
}

#[derive(Default)]
pub struct Completer {
    /// (file name, repository path) of changed files.
    files: Vec<(String, String)>,
    /// Words from recent commit messages, most used first.
    history: Vec<String>,
    /// Lowercase words that are never flagged: file name parts and history.
    known: HashSet<String>,
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '/' | '\'')
}

/// Splits `Foo_barBaz-qux.kt` into lowercase parts: foo, bar, baz, qux, kt.
fn ident_parts(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut prev_lower = false;
    for c in s.chars() {
        if !c.is_alphanumeric() {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            prev_lower = false;
            continue;
        }
        if c.is_uppercase() && prev_lower && !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
        prev_lower = c.is_lowercase() || c.is_numeric();
        cur.extend(c.to_lowercase());
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn starts_with_ci(s: &str, prefix: &str) -> bool {
    s.len() >= prefix.len()
        && s.is_char_boundary(prefix.len())
        && s[..prefix.len()].eq_ignore_ascii_case(prefix)
}

/// Gives a dictionary word the capitalisation of what was typed.
fn match_case(word: &str, typed: &str) -> String {
    let mut t = typed.chars();
    match t.next() {
        Some(c) if c.is_uppercase() => {
            if typed.len() > 1 && typed.chars().all(|c| !c.is_lowercase()) {
                return word.to_uppercase();
            }
            let mut w = word.chars();
            match w.next() {
                Some(f) => f.to_uppercase().chain(w).collect(),
                None => String::new(),
            }
        }
        _ => word.to_string(),
    }
}

impl Completer {
    pub fn new(paths: &[String], messages: &[&str]) -> Self {
        let mut known = HashSet::new();
        let mut files = Vec::new();
        let mut seen = HashSet::new();
        for p in paths {
            let name = p.rsplit('/').next().unwrap_or(p).to_string();
            for part in ident_parts(p) {
                known.insert(part);
            }
            if seen.insert(p.clone()) {
                files.push((name, p.clone()));
            }
        }
        let mut counts: HashMap<String, (u32, String)> = HashMap::new();
        for m in messages {
            for w in m.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '-')) {
                let w = w.trim_matches('-');
                if w.chars().count() < 4 || w.chars().all(|c| c.is_numeric()) || w.len() > 40 {
                    continue;
                }
                let lw = w.to_lowercase();
                let e = counts.entry(lw).or_insert((0, w.to_string()));
                e.0 += 1;
            }
        }
        let mut hist: Vec<(u32, String)> = counts.into_values().filter(|(n, _)| *n >= 2).collect();
        hist.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        hist.truncate(3000);
        for (_, w) in &hist {
            for part in ident_parts(w) {
                known.insert(part);
            }
        }
        let history = hist.into_iter().map(|(_, w)| w).collect();
        Completer {
            files,
            history,
            known,
        }
    }

    /// Completions for the word `prefix`. `subject_start` is true at the start
    /// of the first line, where a commit type fits.
    pub fn suggest(&self, prefix: &str, subject_start: bool, max: usize) -> Vec<Item> {
        let mut out: Vec<Item> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        let mut push = |out: &mut Vec<Item>, item: Item| {
            if out.len() < max && item.insert != prefix && seen.insert(item.insert.to_lowercase()) {
                out.push(item);
            }
        };
        let lower = prefix.to_lowercase();

        if subject_start {
            for (t, desc) in COMMIT_TYPES {
                if t.starts_with(&lower) {
                    push(
                        &mut out,
                        Item {
                            label: format!("{t}:"),
                            insert: format!("{t}: "),
                            kind: Kind::Type,
                            detail: Some(desc.into()),
                        },
                    );
                }
            }
        }

        if prefix.chars().count() >= 2 {
            // Changed files: name or stem, then path; prefix matches before substring ones.
            let path_like = prefix.contains('/');
            let mut later = Vec::new();
            for (name, path) in &self.files {
                let stem = name.rsplit_once('.').map(|(s, _)| s).unwrap_or(name);
                if !path_like
                    && (starts_with_ci(name, prefix)
                        || ident_parts(stem).iter().any(|p| p.starts_with(&lower)))
                {
                    if starts_with_ci(name, prefix) && stem != name.as_str() {
                        push(
                            &mut out,
                            Item {
                                label: stem.to_string(),
                                insert: stem.to_string(),
                                kind: Kind::File,
                                detail: Some(path.clone()),
                            },
                        );
                    }
                    push(
                        &mut out,
                        Item {
                            label: name.clone(),
                            insert: name.clone(),
                            kind: Kind::File,
                            detail: Some(path.clone()),
                        },
                    );
                } else if starts_with_ci(path, prefix) {
                    push(
                        &mut out,
                        Item {
                            label: path.clone(),
                            insert: path.clone(),
                            kind: Kind::Path,
                            detail: None,
                        },
                    );
                } else if lower.len() >= 3 && path.to_lowercase().contains(&lower) {
                    later.push(path.clone());
                }
            }
            for path in later {
                push(
                    &mut out,
                    Item {
                        label: path.clone(),
                        insert: path,
                        kind: Kind::Path,
                        detail: None,
                    },
                );
            }

            let alpha = prefix
                .chars()
                .all(|c| c.is_alphabetic() || c == '\'' || c == '-');
            for w in &self.history {
                if out.len() >= max {
                    break;
                }
                if w.len() > prefix.len() && starts_with_ci(w, prefix) {
                    let insert = if w.chars().any(|c| c.is_uppercase()) {
                        w.clone()
                    } else {
                        match_case(w, prefix)
                    };
                    push(
                        &mut out,
                        Item {
                            label: insert.clone(),
                            insert,
                            kind: Kind::History,
                            detail: None,
                        },
                    );
                }
            }
            if alpha {
                let d = dict();
                for w in &d.common {
                    if w.len() > lower.len() && w.starts_with(&lower) {
                        let s = match_case(w, prefix);
                        push(
                            &mut out,
                            Item {
                                label: s.clone(),
                                insert: s,
                                kind: Kind::Common,
                                detail: None,
                            },
                        );
                    }
                }
                if lower.chars().count() >= 3 {
                    let start = d.words.partition_point(|w| w.as_str() < lower.as_str());
                    let mut matches: Vec<&String> = d.words[start..]
                        .iter()
                        .take_while(|w| w.starts_with(&lower))
                        .filter(|w| w.len() > lower.len())
                        .take(4000)
                        .collect();
                    // Shorter words first: they are more often the intended one.
                    matches.sort_by(|a, b| a.len().cmp(&b.len()).then_with(|| a.cmp(b)));
                    for w in matches {
                        if out.len() >= max {
                            break;
                        }
                        let s = match_case(w, prefix);
                        push(
                            &mut out,
                            Item {
                                label: s.clone(),
                                insert: s,
                                kind: Kind::Word,
                                detail: None,
                            },
                        );
                    }
                }
            }
        }
        out
    }

    /// Snippets offered on an empty word (Ctrl+Space).
    pub fn snippets(&self, subject_start: bool, selected: &[String]) -> Vec<Item> {
        let mut out = Vec::new();
        if subject_start {
            for (t, desc) in COMMIT_TYPES {
                out.push(Item {
                    label: format!("{t}:"),
                    insert: format!("{t}: "),
                    kind: Kind::Type,
                    detail: Some(desc.into()),
                });
            }
        }
        let files: Vec<&String> = if selected.is_empty() {
            self.files.iter().map(|f| &f.1).collect()
        } else {
            selected.iter().collect()
        };
        if !files.is_empty() {
            let list = files
                .iter()
                .map(|p| format!("- {p}"))
                .collect::<Vec<_>>()
                .join("\n");
            out.push(Item {
                label: format!(
                    "List of {} file{}",
                    files.len(),
                    if files.len() == 1 { "" } else { "s" }
                ),
                insert: list,
                kind: Kind::Snippet,
                detail: Some("one “- path” line per file".into()),
            });
            let names = files
                .iter()
                .map(|p| p.rsplit('/').next().unwrap_or(p))
                .collect::<Vec<_>>()
                .join(", ");
            out.push(Item {
                label: "File names, comma separated".into(),
                insert: names,
                kind: Kind::Snippet,
                detail: None,
            });
        }
        for (name, path) in &self.files {
            out.push(Item {
                label: name.clone(),
                insert: name.clone(),
                kind: Kind::File,
                detail: Some(path.clone()),
            });
        }
        out
    }

    pub fn is_known(&self, word: &str) -> bool {
        let lower = word.to_lowercase();
        if self.known.contains(&lower) || in_dict(&lower) {
            return true;
        }
        // Possessives and contractions: check the part before the apostrophe.
        if let Some((base, _)) = lower.split_once('\'') {
            return base.is_empty() || self.known.contains(base) || in_dict(base);
        }
        false
    }

    /// Byte ranges of words that look misspelled. Identifiers, paths, words
    /// with digits or inner capitals, and text in backticks are skipped.
    pub fn misspelled(&self, text: &str) -> Vec<Range<usize>> {
        let mut out = Vec::new();
        let mut in_code = false;
        let mut line_comment = false;
        let mut i = 0;
        let bytes: Vec<(usize, char)> = text.char_indices().collect();
        while i < bytes.len() {
            let (pos, c) = bytes[i];
            if c == '\n' {
                line_comment = false;
                in_code = false;
            }
            if c == '`' {
                in_code = !in_code;
            }
            if c == '#' && (pos == 0 || text[..pos].ends_with('\n')) {
                line_comment = true;
            }
            if !is_word_char(c) {
                i += 1;
                continue;
            }
            let start = pos;
            let mut j = i;
            while j < bytes.len() && is_word_char(bytes[j].1) {
                j += 1;
            }
            let end = if j < bytes.len() {
                bytes[j].0
            } else {
                text.len()
            };
            i = j;
            if in_code || line_comment {
                continue;
            }
            let tok = text[start..end].trim_matches(|c| matches!(c, '.' | '-' | '\''));
            let off = start + text[start..end].find(tok).unwrap_or(0);
            if tok.chars().count() < 3
                || tok.contains(['_', '/', '.'])
                || tok
                    .chars()
                    .any(|c| c.is_numeric() || !c.is_alphabetic() && c != '\'' && c != '-')
                || tok.chars().skip(1).any(|c| c.is_uppercase())
                || text[end..].starts_with(['(', '@', ':']) && !text[end..].starts_with(": ")
            {
                continue;
            }
            // Hyphenated words: every part must be known.
            let mut p = off;
            for part in tok.split('-') {
                if part.chars().count() >= 3 && !self.is_known(part) {
                    out.push(p..p + part.len());
                }
                p += part.len() + 1;
            }
        }
        out
    }

    /// Likely intended words for a misspelling, best first.
    pub fn corrections(&self, word: &str, max: usize) -> Vec<String> {
        let lower = word.to_lowercase();
        let n = lower.chars().count();
        if n < 2 {
            return Vec::new();
        }
        let d = dict();
        let limit = if n <= 4 { 1 } else { 2 };
        let within = |w: &str| {
            let wl = w.chars().count();
            if wl + limit < n || wl > n + limit {
                return None;
            }
            let dist = damerau(&lower, w);
            (dist > 0 && dist <= limit).then_some(dist)
        };
        // (distance, source rank, word): commit vocabulary, then history, then dictionary.
        let mut all: Vec<(usize, u8, String)> = Vec::new();
        for w in &d.common {
            if let Some(dist) = within(w) {
                all.push((dist, 0, w.to_string()));
            }
        }
        for w in &self.history {
            let wl = w.to_lowercase();
            if wl.chars().all(|c| c.is_alphabetic()) {
                if let Some(dist) = within(&wl) {
                    all.push((dist, 1, wl));
                }
            }
        }
        // Most typos keep the first letter; only scan that slice of the dictionary.
        let first = lower.chars().next().unwrap().to_string();
        let start = d.words.partition_point(|w| w.as_str() < first.as_str());
        for w in d.words[start..]
            .iter()
            .take_while(|w| w.starts_with(&first))
        {
            if let Some(dist) = within(w) {
                all.push((dist, 2, w.clone()));
            }
        }
        // Same letters in another order (a swap) is the most common typo.
        let sorted = |w: &str| {
            let mut v: Vec<char> = w.chars().collect();
            v.sort_unstable();
            v
        };
        let letters = sorted(&lower);
        all.sort_by_key(|(dist, rank, w)| {
            (
                *dist,
                sorted(w) != letters,
                *rank,
                w.len().abs_diff(lower.len()),
            )
        });
        let mut seen = HashSet::new();
        all.into_iter()
            .filter(|(_, _, w)| seen.insert(w.clone()))
            .take(max)
            .map(|(_, _, w)| match_case(&w, word))
            .collect()
    }
}

/// Optimal string alignment distance (Damerau–Levenshtein with adjacent swaps).
fn damerau(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let (n, m) = (a.len(), b.len());
    let mut d = vec![vec![0usize; m + 1]; n + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for j in 0..=m {
        d[0][j] = j;
    }
    for i in 1..=n {
        for j in 1..=m {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            d[i][j] = (d[i - 1][j] + 1)
                .min(d[i][j - 1] + 1)
                .min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d[i][j] = d[i][j].min(d[i - 2][j - 2] + 1);
            }
        }
    }
    d[n][m]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c() -> Completer {
        Completer::new(
            &[
                "src/auth/AuthController.kt".into(),
                "src/auth/TotpService.kt".into(),
            ],
            &[
                "Add tests for TotpService",
                "Polish TOTP error messages",
                "Add TOTP verification",
                "Improve verification flow",
            ],
        )
    }

    #[test]
    fn dictionary_decodes() {
        assert!(in_dict("implementation"));
        assert!(in_dict("the"));
        assert!(!in_dict("implemntation"));
    }

    #[test]
    fn files_and_words() {
        let c = c();
        let s = c.suggest("Auth", false, 10);
        assert_eq!(s[0].insert, "AuthController");
        assert_eq!(s[1].insert, "AuthController.kt");
        let s = c.suggest("tot", false, 10);
        assert!(s.iter().any(|i| i.insert == "TotpService.kt"));
        let s = c.suggest("impl", false, 10);
        assert_eq!(s[0].insert, "implement");
        let s = c.suggest("Upd", false, 10);
        assert_eq!(s[0].insert, "Update");
        let s = c.suggest("fe", true, 10);
        assert_eq!(s[0].insert, "feat: ");
        let s = c.suggest("verif", false, 10);
        assert_eq!(s[0].kind, Kind::History);
    }

    #[test]
    fn spelling() {
        let c = c();
        let text = "Fix teh login bug in AuthController and `foo_bar` recieve";
        let bad: Vec<&str> = c.misspelled(text).into_iter().map(|r| &text[r]).collect();
        assert_eq!(bad, vec!["teh", "recieve"]);
        assert!(c
            .misspelled("Add TOTP to totp verification flow")
            .is_empty());
        assert_eq!(c.corrections("recieve", 3)[0], "receive");
        assert_eq!(c.corrections("Teh", 3)[0], "The");
    }
}

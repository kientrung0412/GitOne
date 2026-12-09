//! Fast syntax check of changed files.
//!
//! Real grammars (tree-sitter) for the common languages; for C/C++ and other
//! C-like files (Android.bp, AIDL, Gradle, proto…) a bracket balance check that skips strings
//! and comments using the highlighter's tokenizer. A file parses in a few
//! milliseconds, so whole change lists are checked in the background.

use std::cell::RefCell;
use std::collections::HashMap;

use tree_sitter::{Language, Node, Parser};

use crate::highlight::{self, Highlighter, Tok};

/// Files larger than this are not checked.
pub const MAX_BYTES: usize = 2 << 20;
/// Issues reported per file at most.
const MAX_ISSUES: usize = 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Issue {
    /// 1-based line.
    pub line: usize,
    /// 1-based column (in characters).
    pub col: usize,
    pub message: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Grammar {
    Kotlin,
    Java,
    Python,
    Rust,
    Go,
    JavaScript,
    TypeScript,
    Tsx,
    Json,
    Yaml,
    Xml,
    Bash,
}

impl Grammar {
    fn language(self) -> Language {
        match self {
            Grammar::Kotlin => tree_sitter_kotlin_ng::LANGUAGE.into(),
            Grammar::Java => tree_sitter_java::LANGUAGE.into(),
            Grammar::Python => tree_sitter_python::LANGUAGE.into(),
            Grammar::Rust => tree_sitter_rust::LANGUAGE.into(),
            Grammar::Go => tree_sitter_go::LANGUAGE.into(),
            Grammar::JavaScript => tree_sitter_javascript::LANGUAGE.into(),
            Grammar::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            Grammar::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
            Grammar::Json => tree_sitter_json::LANGUAGE.into(),
            Grammar::Yaml => tree_sitter_yaml::LANGUAGE.into(),
            Grammar::Xml => tree_sitter_xml::LANGUAGE_XML.into(),
            Grammar::Bash => tree_sitter_bash::LANGUAGE.into(),
        }
    }
}

enum Checker {
    Tree(Grammar),
    Brackets(highlight::Lang),
}

fn checker(path: &str) -> Option<Checker> {
    let name = path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(path)
        .to_ascii_lowercase();
    let ext = name.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    let g = match ext {
        "kt" | "kts" => Grammar::Kotlin,
        "java" => Grammar::Java,
        // C and C++ go through the preprocessor-aware bracket check: their
        // grammars trip over macros and `#if` branches in real code.
        "py" | "pyi" | "pyw" => Grammar::Python,
        "rs" => Grammar::Rust,
        "go" => Grammar::Go,
        "js" | "jsx" | "mjs" | "cjs" => Grammar::JavaScript,
        "ts" | "mts" | "cts" => Grammar::TypeScript,
        "tsx" => Grammar::Tsx,
        "json" | "arb" => Grammar::Json,
        "yaml" | "yml" => Grammar::Yaml,
        "xml" | "svg" | "xsd" | "xsl" | "plist" => Grammar::Xml,
        "sh" | "bash" | "zsh" | "ksh" => Grammar::Bash,
        _ => {
            let lang = highlight::detect(&name)?;
            return lang.c_like().then_some(Checker::Brackets(lang));
        }
    };
    Some(Checker::Tree(g))
}

/// Whether files at `path` can be checked.
pub fn supported(path: &str) -> bool {
    checker(path).is_some()
}

thread_local! {
    static PARSERS: RefCell<HashMap<u8, Parser>> = RefCell::new(HashMap::new());
}

/// Syntax issues of a file's text, or `None` when its language is not checked
/// (or the file is binary or too large).
pub fn check(path: &str, text: &[u8]) -> Option<Vec<Issue>> {
    if text.len() > MAX_BYTES || text.contains(&0) {
        return None;
    }
    let text = std::str::from_utf8(text).ok()?;
    match checker(path)? {
        Checker::Tree(g) => {
            let mut issues = tree_check(g, text)?;
            // A grammar recovers from a missing bracket wherever it can, often
            // lines later; the bracket count says which one was left open.
            if !issues.is_empty() {
                if let Some(lang) = highlight::detect(path).filter(|l| l.c_like()) {
                    if let Some(b) = bracket_check(lang, text).into_iter().next() {
                        issues.retain(|i| {
                            !i.message.starts_with("Missing `")
                                || !matches!(&i.message[9..10], ")" | "]" | "}")
                        });
                        issues.insert(0, b);
                        issues.sort_by_key(|i| (i.line, i.col));
                        issues.dedup_by_key(|i| i.line);
                    }
                }
            }
            Some(issues)
        }
        Checker::Brackets(lang) => Some(bracket_check(lang, text)),
    }
}

fn tree_check(g: Grammar, text: &str) -> Option<Vec<Issue>> {
    PARSERS.with(|p| {
        let mut parsers = p.borrow_mut();
        let parser = match parsers.entry(g as u8) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => {
                let mut parser = Parser::new();
                parser.set_language(&g.language()).ok()?;
                e.insert(parser)
            }
        };
        let tree = parser.parse(text, None)?;
        let root = tree.root_node();
        let mut out = Vec::new();
        if root.has_error() {
            collect(root, text, &mut out);
        }
        out.sort_by_key(|i| (i.line, i.col));
        out.dedup_by_key(|i| i.line);
        out.truncate(MAX_ISSUES);
        Some(out)
    })
}

fn collect(node: Node, text: &str, out: &mut Vec<Issue>) {
    if out.len() >= MAX_ISSUES * 2 {
        return;
    }
    if node.is_missing() {
        let what = node.kind();
        let p = node.start_position();
        // Named nodes ("identifier") are things, anonymous ones (";") are tokens.
        let msg = if node.is_named()
            || what.chars().all(|c| c.is_alphanumeric() || c == '_') && what.len() > 2
        {
            format!("Expected {}", what.replace('_', " "))
        } else {
            format!("Missing `{}`", short(what))
        };
        out.push(issue(text, p.row, p.column, msg));
        return;
    }
    if node.is_error() {
        let p = node.start_position();
        // Point at the first token the parser could not place.
        let first = first_leaf(node);
        let snippet = text
            .get(first.start_byte()..first.end_byte())
            .unwrap_or("")
            .lines()
            .next()
            .unwrap_or("")
            .trim();
        let fp = first.start_position();
        let (row, col) = if snippet.is_empty() {
            (p.row, p.column)
        } else {
            (fp.row, fp.column)
        };
        let msg = if snippet.is_empty() {
            "Syntax error".to_string()
        } else {
            format!("Unexpected `{}`", short(snippet))
        };
        out.push(issue(text, row, col, msg));
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.has_error() || child.is_missing() {
            collect(child, text, out);
        }
    }
}

fn first_leaf(node: Node) -> Node {
    let mut n = node;
    while let Some(c) = n.child(0) {
        n = c;
    }
    n
}

fn short(s: &str) -> String {
    let s: String = s.chars().take(32).collect();
    s.replace('`', "'")
}

/// Issue at a 0-based row and byte column.
fn issue(text: &str, row: usize, byte_col: usize, message: String) -> Issue {
    let line = text.lines().nth(row).unwrap_or("");
    let col = line
        .get(..byte_col.min(line.len()))
        .map(|s| s.chars().count())
        .unwrap_or(byte_col);
    Issue {
        line: row + 1,
        col: col + 1,
        message,
    }
}

fn bracket_check(lang: highlight::Lang, text: &str) -> Vec<Issue> {
    let mut h = Highlighter::new(lang);
    // (char, line, col)
    let mut stack: Vec<(char, usize, usize)> = Vec::new();
    // Bracket stacks saved at `#if`: each `#elif` / `#else` branch starts from it.
    let mut conds: Vec<Vec<(char, usize, usize)>> = Vec::new();
    let mut continued = false;
    let mut out = Vec::new();
    for (row, line) in text.lines().enumerate() {
        if lang.preprocessor() {
            let t = line.trim_start();
            let directive = continued || t.starts_with('#');
            if directive {
                if !continued {
                    let word: String = t[1..]
                        .trim_start()
                        .chars()
                        .take_while(|c| c.is_ascii_alphabetic())
                        .collect();
                    match word.as_str() {
                        "if" | "ifdef" | "ifndef" => conds.push(stack.clone()),
                        "elif" | "else" | "elifdef" | "elifndef" => {
                            if let Some(saved) = conds.last() {
                                stack = saved.clone();
                            }
                        }
                        "endif" => {
                            conds.pop();
                        }
                        _ => {}
                    }
                }
                continued = line.trim_end().ends_with('\\');
                // Keep the highlighter's comment state in step.
                h.line(line);
                continue;
            }
        }
        let spans = h.line(line);
        let skip = |i: usize| {
            spans
                .iter()
                .any(|(r, t)| r.contains(&i) && matches!(t, Tok::String | Tok::Comment))
        };
        for (col, (i, c)) in line.char_indices().enumerate() {
            match c {
                '(' | '[' | '{' if !skip(i) => stack.push((c, row + 1, col + 1)),
                ')' | ']' | '}' if !skip(i) => {
                    let want = match c {
                        ')' => '(',
                        ']' => '[',
                        _ => '{',
                    };
                    match stack.pop() {
                        Some((open, ..)) if open == want => {}
                        Some((open, l, cl)) => {
                            // The open bracket is usually the mistake: point there.
                            out.push(Issue {
                                line: l,
                                col: cl,
                                message: format!(
                                    "`{open}` is not closed (`{c}` found at {}:{})",
                                    row + 1,
                                    col + 1
                                ),
                            });
                            return out;
                        }
                        None => {
                            out.push(Issue {
                                line: row + 1,
                                col: col + 1,
                                message: format!("Unmatched `{c}`"),
                            });
                            return out;
                        }
                    }
                }
                _ => {}
            }
        }
    }
    if let Some((open, l, c)) = stack.pop() {
        let close = match open {
            '(' => ')',
            '[' => ']',
            _ => '}',
        };
        out.push(Issue {
            line: l,
            col: c,
            message: format!("`{open}` is never closed (missing `{close}`)"),
        });
    }
    out
}

/// Drops issues whose line also has an issue in the committed version, so
/// constructs the grammar does not know (and old breakage) are not reported
/// as new. Returns how many were dropped.
pub fn drop_preexisting(
    issues: &mut Vec<Issue>,
    new_text: &[u8],
    old_text: &[u8],
    path: &str,
) -> usize {
    if issues.is_empty() {
        return 0;
    }
    let Some(old_issues) = check(path, old_text) else {
        return 0;
    };
    if old_issues.is_empty() {
        return 0;
    }
    let lines = |t: &[u8]| -> Vec<String> {
        String::from_utf8_lossy(t)
            .lines()
            .map(|l| l.trim().to_string())
            .collect()
    };
    let (new_lines, old_lines) = (lines(new_text), lines(old_text));
    let old_set: std::collections::HashSet<(&str, &str)> = old_issues
        .iter()
        .filter_map(|i| {
            old_lines
                .get(i.line - 1)
                .map(|l| (l.as_str(), i.message.as_str()))
        })
        .collect();
    let before = issues.len();
    issues.retain(|i| {
        let l = new_lines.get(i.line - 1).map(|l| l.as_str()).unwrap_or("");
        !old_set.contains(&(l, i.message.as_str()))
    });
    before - issues.len()
}

/// Checks a file of the working tree. `base` (e.g. `HEAD:old/path.kt`) is the
/// committed version: issues it already has are left out. Returns the issues and
/// how many were left out, or `None` when the file is not checked.
pub fn check_file(
    repo: &crate::git::Repo,
    path: &str,
    base: Option<String>,
) -> Option<(Vec<Issue>, usize)> {
    if !supported(path) {
        return None;
    }
    let full = repo.root.join(path);
    if std::fs::metadata(&full).ok()?.len() as usize > MAX_BYTES {
        return None;
    }
    let text = std::fs::read(&full).ok()?;
    let mut issues = check(path, &text)?;
    let mut hidden = 0;
    if !issues.is_empty() {
        if let Some(spec) = base {
            if let Some(Some(old)) = repo.cat_files(&[spec]).pop() {
                hidden = drop_preexisting(&mut issues, &text, &old, path);
            }
        }
    }
    Some((issues, hidden))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn errs(path: &str, src: &str) -> Vec<Issue> {
        check(path, src.as_bytes()).expect("supported")
    }

    #[test]
    fn kotlin() {
        let ok = r#"
package a.b

import kotlinx.coroutines.flow.MutableStateFlow

sealed interface UiState {
    data object Loading : UiState
    data class Ready(val items: List<String>) : UiState
}

class MviViewModel(private val repo: Repo) : ViewModel() {
    private val _state = MutableStateFlow<UiState>(UiState.Loading)
    val state = _state.asStateFlow()

    fun load() = viewModelScope.launch {
        val items = repo.items().filter { it.isNotBlank() }.map { "${it}!" }
        _state.value = when {
            items.isEmpty() -> UiState.Loading
            else -> UiState.Ready(items)
        }
    }

    @Composable
    fun Screen(modifier: Modifier = Modifier) {
        Column(modifier) { Text(text = "Hi") }
    }
}
"#;
        assert_eq!(errs("A.kt", ok), vec![]);
        let bad = "class A {\n    fun f() {\n        val x = (1 + 2\n    }\n}\n";
        let e = errs("A.kt", bad);
        assert_eq!(e[0].line, 3, "{e:?}");
    }

    #[test]
    fn java_and_json() {
        assert_eq!(
            errs("A.java", "class A { void f() { int x = 1; } }"),
            vec![]
        );
        assert!(!errs("A.java", "class A { void f() { int x = 1 } }").is_empty());
        assert_eq!(errs("a.json", r#"{"a": [1, 2], "b": {"c": null}}"#), vec![]);
        assert!(!errs("a.json", r#"{"a": [1, 2,, "b": 3}"#).is_empty());
    }

    #[test]
    fn xml_yaml() {
        assert_eq!(
            errs("l.xml", "<?xml version=\"1.0\"?>\n<a x=\"1\"><b/></a>\n"),
            vec![]
        );
        assert!(!errs("l.xml", "<a><b></a>\n").is_empty());
        assert_eq!(errs("c.yml", "a:\n  - b\n  - c: 1\n"), vec![]);
    }

    #[test]
    fn brackets() {
        assert_eq!(
            errs(
                "Android.bp",
                "cc_library {\n    name: \"x{\", // }\n    srcs: [\"a.c\"],\n}\n"
            ),
            vec![]
        );
        let e = errs("Android.bp", "cc_library {\n    srcs: [\"a.c\",\n}\n");
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].line, 2);
        assert!(e[0].message.contains("found at 3:1"), "{e:?}");
        let e = errs("I.aidl", "interface I {\n void f();\n");
        assert_eq!(e[0].line, 1);
        let c = "#define M(x) { x\nint f(int a) {\n#ifdef A\n  if (a) {\n#else\n  if (!a) {\n#endif\n    g('{');\n  }\n  return 0;\n}\n";
        assert_eq!(errs("a.c", c), vec![]);
        assert_eq!(errs("a.cpp", "int f() {\n  return (1;\n}\n").len(), 1);
    }

    #[test]
    fn preexisting_is_dropped() {
        let old = b"class A {\n  int x = ;\n}\n";
        let new = b"class A {\n  int y;\n  int x = ;\n}\n";
        let mut e = check("A.java", new).unwrap();
        assert!(!e.is_empty());
        let n = drop_preexisting(&mut e, new, old, "A.java");
        assert!(n > 0);
        assert!(e.is_empty());
    }

    #[test]
    fn unsupported() {
        assert!(check("a.png", b"x").is_none());
        assert!(check("README.md", b"x").is_none());
    }
}

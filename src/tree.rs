//! Turns slash-separated names (file paths, branch names) into the rows of a
//! collapsible tree. Branch leaves that start with the same task key
//! (`PROJ-123-login`, `PROJ-123-tests`) are gathered in a folder of their own.

use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Clone, Debug, PartialEq)]
pub enum TreeRow {
    Folder {
        /// Unique, stable id (scope + path) used to remember the open state.
        key: String,
        label: String,
        depth: usize,
        /// Every item below this folder.
        items: Vec<usize>,
        open: bool,
        /// A group made from a task key rather than a real path segment.
        task: bool,
    },
    Leaf {
        item: usize,
        label: String,
        depth: usize,
    },
}

pub struct Options<'a> {
    /// Key prefix, so different lists do not share open/closed state.
    pub scope: &'a str,
    /// Merge folder chains with a single child (`src/main/java`).
    pub compress: bool,
    /// Group leaves sharing a task key.
    pub task_groups: bool,
    /// Open state chosen by the user, by key.
    pub overrides: &'a HashMap<String, bool>,
    /// Open state of a folder nobody toggled, by depth.
    pub default_open: &'a dyn Fn(usize) -> bool,
    /// Show everything (while filtering).
    pub expand_all: bool,
}

/// The ticket id a branch name starts with: `ABC-123`, `abc_123`, `#123`, `123`.
pub fn task_key(name: &str) -> Option<&str> {
    let b = name.as_bytes();
    let hash = b.first() == Some(&b'#');
    let start = usize::from(hash);
    let mut i = start;
    let min_digits = if b.get(i).is_some_and(|c| c.is_ascii_alphabetic()) {
        // Project part: a letter, then letters or digits, then '-' or '_'.
        while i < b.len() && b[i].is_ascii_alphanumeric() {
            i += 1;
        }
        let project = &name[start..i];
        // `v2-…` is a version, not a project.
        let version = project.len() > 1
            && project.starts_with(['v', 'V'])
            && project[1..].bytes().all(|c| c.is_ascii_digit());
        if version || !matches!(b.get(i), Some(b'-' | b'_')) {
            return None;
        }
        i += 1;
        1
    } else if hash {
        1
    } else {
        2
    };
    let digits_start = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    if i - digits_start < min_digits {
        return None;
    }
    // The number must end the token.
    if b.get(i).is_some_and(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    Some(&name[..i])
}

#[derive(Default)]
struct Node {
    dirs: BTreeMap<String, Node>,
    leaves: Vec<(String, usize)>,
}

impl Node {
    fn insert(&mut self, segs: &[&str], item: usize) {
        match segs {
            [] => {}
            [leaf] => self.leaves.push((leaf.to_string(), item)),
            [dir, rest @ ..] => self
                .dirs
                .entry(dir.to_string())
                .or_default()
                .insert(rest, item),
        }
    }

    fn items(&self, out: &mut Vec<usize>) {
        for d in self.dirs.values() {
            d.items(out);
        }
        out.extend(self.leaves.iter().map(|(_, i)| *i));
    }
}

/// Builds the visible rows for `(item, name)` pairs.
pub fn build(names: &[(usize, &str)], opts: &Options) -> Vec<TreeRow> {
    let mut root = Node::default();
    for (item, name) in names {
        let segs: Vec<&str> = name.split('/').filter(|s| !s.is_empty()).collect();
        root.insert(&segs, *item);
    }
    let mut rows = Vec::new();
    emit(&root, opts.scope, 0, opts, &mut rows);
    rows
}

fn is_open(key: &str, depth: usize, opts: &Options) -> bool {
    opts.expand_all
        || opts
            .overrides
            .get(key)
            .copied()
            .unwrap_or_else(|| (opts.default_open)(depth))
}

fn emit(node: &Node, path: &str, depth: usize, opts: &Options, rows: &mut Vec<TreeRow>) {
    for (name, child) in &node.dirs {
        let mut label = name.clone();
        let mut key = format!("{path}/{name}");
        let mut cur = child;
        if opts.compress {
            while cur.leaves.is_empty() && cur.dirs.len() == 1 {
                let (n, c) = cur.dirs.iter().next().unwrap();
                label.push('/');
                label.push_str(n);
                key.push('/');
                key.push_str(n);
                cur = c;
            }
        }
        let mut items = Vec::new();
        cur.items(&mut items);
        let open = is_open(&key, depth, opts);
        rows.push(TreeRow::Folder {
            key: key.clone(),
            label,
            depth,
            items,
            open,
            task: false,
        });
        if open {
            emit(cur, &key, depth + 1, opts, rows);
        }
    }

    let mut leaves: Vec<&(String, usize)> = node.leaves.iter().collect();
    leaves.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    if opts.task_groups {
        let mut groups: BTreeMap<String, Vec<&(String, usize)>> = BTreeMap::new();
        for l in &leaves {
            if let Some(k) = task_key(&l.0) {
                groups.entry(k.to_uppercase()).or_default().push(l);
            }
        }
        groups.retain(|_, v| v.len() >= 2);
        let grouped: HashSet<usize> = groups.values().flatten().map(|l| l.1).collect();
        for (k, members) in &groups {
            let key = format!("{path}/#{k}");
            let open = is_open(&key, depth, opts);
            let label = task_key(&members[0].0).unwrap_or(k).to_string();
            rows.push(TreeRow::Folder {
                key,
                label,
                depth,
                items: members.iter().map(|l| l.1).collect(),
                open,
                task: true,
            });
            if open {
                for l in members {
                    rows.push(TreeRow::Leaf {
                        item: l.1,
                        label: l.0.clone(),
                        depth: depth + 1,
                    });
                }
            }
        }
        leaves.retain(|l| !grouped.contains(&l.1));
    }
    for l in leaves {
        rows.push(TreeRow::Leaf {
            item: l.1,
            label: l.0.clone(),
            depth,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_keys() {
        assert_eq!(task_key("PROJ-123-login"), Some("PROJ-123"));
        assert_eq!(task_key("proj_45_fix"), Some("proj_45"));
        assert_eq!(task_key("ABC2-7"), Some("ABC2-7"));
        assert_eq!(task_key("#88-crash"), Some("#88"));
        assert_eq!(task_key("1234-hotfix"), Some("1234"));
        assert_eq!(task_key("main"), None);
        assert_eq!(task_key("login-timeout"), None);
        assert_eq!(task_key("release-2x"), None);
        assert_eq!(task_key("v2-old"), None);
    }

    #[test]
    fn tree_rows() {
        let names = [
            (0, "feature/PROJ-1-login"),
            (1, "feature/PROJ-1-tests"),
            (2, "feature/auth"),
            (3, "main"),
            (4, "fix/login-timeout"),
        ];
        let toggled = HashMap::new();
        let opts = Options {
            scope: "l",
            compress: false,
            task_groups: true,
            overrides: &toggled,
            default_open: &|_| true,
            expand_all: false,
        };
        let rows = build(&names, &opts);
        let labels: Vec<String> = rows
            .iter()
            .map(|r| match r {
                TreeRow::Folder {
                    label,
                    depth,
                    items,
                    ..
                } => format!("{}[{label} {}]", " ".repeat(*depth), items.len()),
                TreeRow::Leaf { label, depth, .. } => format!("{}{label}", " ".repeat(*depth)),
            })
            .collect();
        assert_eq!(
            labels,
            vec![
                "[feature 3]",
                " [PROJ-1 2]",
                "  PROJ-1-login",
                "  PROJ-1-tests",
                " auth",
                "[fix 1]",
                " login-timeout",
                "main"
            ]
        );

        let files = [
            (0, "src/main/java/A.java"),
            (1, "src/main/java/B.java"),
            (2, "README.md"),
        ];
        let opts = Options {
            scope: "c",
            compress: true,
            task_groups: false,
            overrides: &toggled,
            default_open: &|_| true,
            expand_all: false,
        };
        let rows = build(&files, &opts);
        assert!(matches!(&rows[0], TreeRow::Folder { label, .. } if label == "src/main/java"));
        assert_eq!(rows.len(), 4);
    }
}

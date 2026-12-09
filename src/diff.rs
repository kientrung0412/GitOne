//! Parsing of unified diffs into rows for the side-by-side and unified views.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    Context,
    Added,
    Removed,
    /// Removed/added line that belongs to a changed block (rendered in blue).
    Changed,
    Filler,
    Hunk,
}

#[derive(Clone, Debug)]
pub struct Side {
    pub no: Option<usize>,
    pub text: String,
    pub kind: LineKind,
}

impl Side {
    fn filler() -> Self {
        Side {
            no: None,
            text: String::new(),
            kind: LineKind::Filler,
        }
    }
}

#[derive(Clone, Debug)]
pub struct SplitRow {
    pub left: Side,
    pub right: Side,
    /// (change block, index inside the block) for rows of a change.
    pub change: Option<(usize, usize)>,
}

/// One run of removed/added lines: what rollback restores.
#[derive(Clone, Debug, Default)]
pub struct Block {
    /// First removed line in the old file (1-based); where the block sits if nothing was removed.
    #[allow(dead_code)]
    pub old_start: usize,
    pub old: Vec<String>,
    /// First added line in the new file (1-based); insertion point if nothing was added.
    pub new_start: usize,
    pub new_len: usize,
}

#[derive(Clone, Debug)]
pub struct UnifiedRow {
    pub old_no: Option<usize>,
    pub new_no: Option<usize>,
    pub text: String,
    pub kind: LineKind,
    pub change: Option<(usize, usize)>,
}

#[derive(Clone, Debug, Default)]
pub struct FileDiff {
    pub split: Vec<SplitRow>,
    pub unified: Vec<UnifiedRow>,
    pub added: usize,
    pub removed: usize,
    pub binary: bool,
    pub crlf: bool,
    pub blocks: Vec<Block>,
}

/// Parse the diff of a single file.
pub fn parse(diff: &str) -> FileDiff {
    let mut out = FileDiff::default();
    let mut old_no = 0usize;
    let mut new_no = 0usize;
    let mut in_hunk = false;
    let mut removed: Vec<(usize, String)> = Vec::new();
    let mut added: Vec<(usize, String)> = Vec::new();
    let mut first_hunk = true;

    fn flush(
        out: &mut FileDiff,
        removed: &mut Vec<(usize, String)>,
        added: &mut Vec<(usize, String)>,
        old_no: usize,
        new_no: usize,
    ) {
        if removed.is_empty() && added.is_empty() {
            return;
        }
        let bi = out.blocks.len();
        out.blocks.push(Block {
            old_start: old_no - removed.len(),
            old: removed.iter().map(|(_, t)| t.clone()).collect(),
            new_start: new_no - added.len(),
            new_len: added.len(),
        });
        let both = !removed.is_empty() && !added.is_empty();
        let n = removed.len().max(added.len());
        for i in 0..n {
            let left = removed.get(i).map(|(no, t)| Side {
                no: Some(*no),
                text: t.clone(),
                kind: if both && i < added.len() {
                    LineKind::Changed
                } else {
                    LineKind::Removed
                },
            });
            let right = added.get(i).map(|(no, t)| Side {
                no: Some(*no),
                text: t.clone(),
                kind: if both && i < removed.len() {
                    LineKind::Changed
                } else {
                    LineKind::Added
                },
            });
            out.split.push(SplitRow {
                left: left.unwrap_or_else(Side::filler),
                right: right.unwrap_or_else(Side::filler),
                change: Some((bi, i)),
            });
        }
        for (k, (no, t)) in removed.drain(..).enumerate() {
            out.unified.push(UnifiedRow {
                old_no: Some(no),
                new_no: None,
                text: t,
                kind: LineKind::Removed,
                change: Some((bi, k)),
            });
        }
        for (k, (no, t)) in added.drain(..).enumerate() {
            out.unified.push(UnifiedRow {
                old_no: None,
                new_no: Some(no),
                text: t,
                kind: LineKind::Added,
                change: Some((bi, k)),
            });
        }
    }

    for raw in diff.split('\n') {
        if raw.ends_with('\r') {
            out.crlf = true;
        }
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if line.starts_with("@@") {
            flush(&mut out, &mut removed, &mut added, old_no, new_no);
            in_hunk = true;
            // @@ -a,b +c,d @@
            let mut parts = line.split_whitespace().skip(1);
            let o = parts.next().unwrap_or("-0");
            let n = parts.next().unwrap_or("+0");
            old_no = o
                .trim_start_matches('-')
                .split(',')
                .next()
                .and_then(|x| x.parse().ok())
                .unwrap_or(0);
            new_no = n
                .trim_start_matches('+')
                .split(',')
                .next()
                .and_then(|x| x.parse().ok())
                .unwrap_or(0);
            if old_no == 0 {
                old_no = 1;
            }
            if new_no == 0 {
                new_no = 1;
            }
            if !first_hunk {
                let text = line.to_string();
                out.split.push(SplitRow {
                    left: Side {
                        no: None,
                        text: text.clone(),
                        kind: LineKind::Hunk,
                    },
                    right: Side {
                        no: None,
                        text: text.clone(),
                        kind: LineKind::Hunk,
                    },
                    change: None,
                });
                out.unified.push(UnifiedRow {
                    old_no: None,
                    new_no: None,
                    text,
                    kind: LineKind::Hunk,
                    change: None,
                });
            }
            first_hunk = false;
            continue;
        }
        if !in_hunk {
            if line.starts_with("Binary files") || line.starts_with("GIT binary patch") {
                out.binary = true;
            }
            continue;
        }
        if line.starts_with("diff --git") {
            flush(&mut out, &mut removed, &mut added, old_no, new_no);
            in_hunk = false;
            continue;
        }
        if let Some(rest) = line.strip_prefix('+') {
            added.push((new_no, rest.to_string()));
            new_no += 1;
            out.added += 1;
        } else if let Some(rest) = line.strip_prefix('-') {
            removed.push((old_no, rest.to_string()));
            old_no += 1;
            out.removed += 1;
        } else if line.starts_with('\\') {
            continue;
        } else if let Some(rest) = line.strip_prefix(' ') {
            flush(&mut out, &mut removed, &mut added, old_no, new_no);
            out.split.push(SplitRow {
                left: Side {
                    no: Some(old_no),
                    text: rest.to_string(),
                    kind: LineKind::Context,
                },
                right: Side {
                    no: Some(new_no),
                    text: rest.to_string(),
                    kind: LineKind::Context,
                },
                change: None,
            });
            out.unified.push(UnifiedRow {
                old_no: Some(old_no),
                new_no: Some(new_no),
                text: rest.to_string(),
                kind: LineKind::Context,
                change: None,
            });
            old_no += 1;
            new_no += 1;
        } else if line.is_empty() {
            // Trailing newline of the diff output.
            continue;
        }
    }
    flush(&mut out, &mut removed, &mut added, old_no, new_no);
    out
}

/// Split a multi-file patch (e.g. a shelf) into (path, single-file diff) pairs.
pub fn split_patch(patch: &str) -> Vec<(String, String, char)> {
    let mut out: Vec<(String, String, char)> = Vec::new();
    let mut current: Option<(String, String, char)> = None;
    for line in patch.split_inclusive('\n') {
        if line.starts_with("diff --git ") {
            if let Some(c) = current.take() {
                out.push(c);
            }
            let rest = line.trim_end().trim_start_matches("diff --git ");
            let path = rest
                .rsplit_once(" b/")
                .map(|(_, b)| b.to_string())
                .unwrap_or_else(|| rest.to_string());
            current = Some((path, String::new(), 'M'));
        }
        if let Some(c) = current.as_mut() {
            if line.starts_with("new file") {
                c.2 = 'A';
            } else if line.starts_with("deleted file") {
                c.2 = 'D';
            } else if line.starts_with("rename to") {
                c.2 = 'R';
            }
            c.1.push_str(line);
        }
    }
    if let Some(c) = current.take() {
        out.push(c);
    }
    out
}

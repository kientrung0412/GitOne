//! Line-based editing of a working-tree file that keeps each line's own ending
//! (LF / CRLF) and the presence of a final newline.

use anyhow::{bail, Context as _, Result};
use std::path::Path;

use crate::diff::Block;

pub struct TextFile {
    /// (text without ending, ending)
    lines: Vec<(String, &'static str)>,
    default_eol: &'static str,
}

impl TextFile {
    pub fn load(path: &Path) -> Result<TextFile> {
        let bytes =
            std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
        let Ok(text) = String::from_utf8(bytes) else {
            bail!("{} is not UTF-8 text; edit it in an editor", path.display());
        };
        Ok(Self::parse(&text))
    }

    pub fn parse(text: &str) -> TextFile {
        let crlf = text.matches("\r\n").count();
        let lf = text.matches('\n').count() - crlf;
        let default_eol = if crlf > lf { "\r\n" } else { "\n" };
        let mut lines = Vec::new();
        for piece in text.split_inclusive('\n') {
            if let Some(t) = piece.strip_suffix("\r\n") {
                lines.push((t.to_string(), "\r\n"));
            } else if let Some(t) = piece.strip_suffix('\n') {
                lines.push((t.to_string(), "\n"));
            } else {
                lines.push((piece.to_string(), ""));
            }
        }
        TextFile { lines, default_eol }
    }

    pub fn text(&self) -> String {
        let mut s = String::new();
        for (t, e) in &self.lines {
            s.push_str(t);
            s.push_str(e);
        }
        s
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        std::fs::write(path, self.text())
            .with_context(|| format!("cannot write {}", path.display()))
    }

    pub fn line(&self, i: usize) -> Option<&str> {
        self.lines.get(i).map(|(t, _)| t.as_str())
    }

    /// Replace `len` lines starting at `start` (0-based) with `new`.
    pub fn splice(&mut self, start: usize, len: usize, new: &[String]) {
        let start = start.min(self.lines.len());
        let end = (start + len).min(self.lines.len());
        // The last line keeps "no final newline" if it is replaced at the end of the file.
        let tail_eol = if end == self.lines.len() && end > start {
            self.lines[end - 1].1
        } else {
            self.default_eol
        };
        let mut repl: Vec<(String, &'static str)> =
            new.iter().map(|t| (t.clone(), self.default_eol)).collect();
        if let Some(last) = repl.last_mut() {
            if end == self.lines.len() {
                last.1 = tail_eol;
            }
        }
        // Inserting after a final line without newline: give that line one.
        if start == self.lines.len()
            && start > 0
            && !repl.is_empty()
            && self.lines[start - 1].1.is_empty()
        {
            self.lines[start - 1].1 = self.default_eol;
            if let Some(last) = repl.last_mut() {
                last.1 = "";
            }
        }
        // Deleting the final lines: the new last line loses its newline only if the old one had none.
        let removing_tail = end == self.lines.len() && repl.is_empty() && end > start;
        self.lines.splice(start..end, repl);
        if removing_tail && tail_eol.is_empty() {
            if let Some(last) = self.lines.last_mut() {
                last.1 = "";
            }
        }
    }

    pub fn set_line(&mut self, i: usize, text: &str) {
        if let Some(l) = self.lines.get_mut(i) {
            l.0 = text.to_string();
        }
    }

    /// Restore a whole change block to its HEAD version.
    pub fn revert_block(&mut self, b: &Block) {
        self.splice(b.new_start.saturating_sub(1), b.new_len, &b.old);
    }

    /// Restore one row (index `k`) of a change block.
    pub fn revert_row(&mut self, b: &Block, k: usize) {
        let base = b.new_start.saturating_sub(1);
        let has_old = k < b.old.len();
        let has_new = k < b.new_len;
        match (has_old, has_new) {
            (true, true) => self.set_line(base + k, &b.old[k]),
            (false, true) => self.splice(base + k, 1, &[]),
            (true, false) => self.splice(base + b.new_len, 0, &[b.old[k].clone()]),
            (false, false) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff;

    fn diff_of(old: &str, new: &str) -> diff::FileDiff {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("gitone-tf-{}-{n}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let (a, b) = (dir.join("a"), dir.join("b"));
        std::fs::write(&a, old).unwrap();
        std::fs::write(&b, new).unwrap();
        let out = std::process::Command::new("git")
            .args(["diff", "--no-index", "-U100000", "--"])
            .arg(&a)
            .arg(&b)
            .output()
            .unwrap();
        diff::parse(&String::from_utf8_lossy(&out.stdout))
    }

    #[test]
    fn revert_blocks_restores_old() {
        let old = "a\nb\nc\nd\ne\n";
        let new = "a\nB\nc\nx\ny\ne\n";
        let d = diff_of(old, new);
        let mut f = TextFile::parse(new);
        for b in d.blocks.iter().rev() {
            f.revert_block(b);
        }
        assert_eq!(f.text(), old);
    }

    #[test]
    fn revert_rows_one_by_one() {
        let old = "1\n2\n3\n";
        let new = "1\nX\nY\nZ\n3\n";
        let d = diff_of(old, new);
        assert_eq!(d.blocks.len(), 1);
        let b = &d.blocks[0];
        // row 0: 2 -> X (changed), rows 1, 2: added
        let mut f = TextFile::parse(new);
        f.revert_row(b, 2);
        assert_eq!(f.text(), "1\nX\nY\n3\n");
        let mut f = TextFile::parse(new);
        f.revert_row(b, 0);
        assert_eq!(f.text(), "1\n2\nY\nZ\n3\n");
        // pure deletion
        let d = diff_of("1\n2\n3\n", "1\n3\n");
        let mut f = TextFile::parse("1\n3\n");
        f.revert_row(&d.blocks[0], 0);
        assert_eq!(f.text(), "1\n2\n3\n");
    }

    #[test]
    fn keeps_crlf_and_missing_final_newline() {
        let mut f = TextFile::parse("a\r\nb\r\nc");
        f.set_line(1, "B");
        f.splice(3, 0, &["d".into()]);
        assert_eq!(f.text(), "a\r\nB\r\nc\r\nd");
        f.splice(3, 1, &[]);
        assert_eq!(f.text(), "a\r\nB\r\nc");
    }
}

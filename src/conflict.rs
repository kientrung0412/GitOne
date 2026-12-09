//! Three-way conflict model built from `git merge-file --diff3` output
//! (or from conflict markers in the working file as a fallback).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub enum Resolution {
    Unresolved,
    Ours,
    Theirs,
    OursThenTheirs,
    TheirsThenOurs,
    Neither,
}

#[derive(Clone, Debug)]
pub enum Segment {
    Common(Vec<String>),
    Conflict {
        ours: Vec<String>,
        base: Option<Vec<String>>,
        theirs: Vec<String>,
        resolution: Resolution,
    },
}

#[derive(Clone, Debug, Default)]
pub struct ConflictDoc {
    pub path: String,
    pub segments: Vec<Segment>,
    pub crlf: bool,
    pub trailing_newline: bool,
}

impl ConflictDoc {
    pub fn parse(path: &str, text: &str) -> ConflictDoc {
        let crlf = text.contains("\r\n");
        let trailing_newline = text.ends_with('\n');
        let mut segments = Vec::new();
        let mut common: Vec<String> = Vec::new();
        #[derive(PartialEq)]
        enum St {
            Common,
            Ours,
            Base,
            Theirs,
        }
        let mut st = St::Common;
        let mut ours = Vec::new();
        let mut base: Option<Vec<String>> = None;
        let mut theirs = Vec::new();
        for line in text.lines() {
            let line = line.strip_suffix('\r').unwrap_or(line);
            match st {
                St::Common if line.starts_with("<<<<<<<") => {
                    if !common.is_empty() {
                        segments.push(Segment::Common(std::mem::take(&mut common)));
                    }
                    st = St::Ours;
                }
                St::Common => common.push(line.to_string()),
                St::Ours if line.starts_with("|||||||") => {
                    base = Some(Vec::new());
                    st = St::Base;
                }
                St::Ours | St::Base if line.starts_with("=======") => st = St::Theirs,
                St::Ours => ours.push(line.to_string()),
                St::Base => base.get_or_insert_with(Vec::new).push(line.to_string()),
                St::Theirs if line.starts_with(">>>>>>>") => {
                    segments.push(Segment::Conflict {
                        ours: std::mem::take(&mut ours),
                        base: base.take(),
                        theirs: std::mem::take(&mut theirs),
                        resolution: Resolution::Unresolved,
                    });
                    st = St::Common;
                }
                St::Theirs => theirs.push(line.to_string()),
            }
        }
        if !common.is_empty() {
            segments.push(Segment::Common(common));
        }
        ConflictDoc {
            path: path.to_string(),
            segments,
            crlf,
            trailing_newline,
        }
    }

    pub fn conflict_count(&self) -> usize {
        self.segments
            .iter()
            .filter(|s| matches!(s, Segment::Conflict { .. }))
            .count()
    }

    pub fn unresolved(&self) -> usize {
        self.segments
            .iter()
            .filter(|s| {
                matches!(
                    s,
                    Segment::Conflict {
                        resolution: Resolution::Unresolved,
                        ..
                    }
                )
            })
            .count()
    }

    pub fn set(&mut self, index: usize, res: Resolution) {
        if let Some(Segment::Conflict { resolution, .. }) = self.segments.get_mut(index) {
            *resolution = res;
        }
    }

    pub fn set_all(&mut self, res: Resolution) {
        for s in &mut self.segments {
            if let Segment::Conflict { resolution, .. } = s {
                *resolution = res;
            }
        }
    }

    pub fn reset(&mut self) {
        self.set_all(Resolution::Unresolved);
    }

    /// Resolve blocks where only one side changed relative to the base,
    /// or where both sides made the same change. Returns how many were resolved.
    pub fn apply_non_conflicting(&mut self) -> usize {
        let mut n = 0;
        for s in &mut self.segments {
            if let Segment::Conflict {
                ours,
                base,
                theirs,
                resolution,
            } = s
            {
                if *resolution != Resolution::Unresolved {
                    continue;
                }
                if ours == theirs {
                    *resolution = Resolution::Ours;
                    n += 1;
                } else if let Some(b) = base {
                    if b == ours {
                        *resolution = Resolution::Theirs;
                        n += 1;
                    } else if b == theirs {
                        *resolution = Resolution::Ours;
                        n += 1;
                    }
                }
            }
        }
        n
    }

    pub fn resolved_lines(res: Resolution, ours: &[String], theirs: &[String]) -> Vec<String> {
        match res {
            Resolution::Unresolved | Resolution::Neither => Vec::new(),
            Resolution::Ours => ours.to_vec(),
            Resolution::Theirs => theirs.to_vec(),
            Resolution::OursThenTheirs => ours.iter().chain(theirs.iter()).cloned().collect(),
            Resolution::TheirsThenOurs => theirs.iter().chain(ours.iter()).cloned().collect(),
        }
    }

    pub fn render(&self) -> String {
        let mut lines: Vec<String> = Vec::new();
        for s in &self.segments {
            match s {
                Segment::Common(l) => lines.extend(l.iter().cloned()),
                Segment::Conflict {
                    ours,
                    theirs,
                    resolution,
                    ..
                } => {
                    if *resolution == Resolution::Unresolved {
                        lines.push("<<<<<<< ours".into());
                        lines.extend(ours.iter().cloned());
                        lines.push("=======".into());
                        lines.extend(theirs.iter().cloned());
                        lines.push(">>>>>>> theirs".into());
                    } else {
                        lines.extend(Self::resolved_lines(*resolution, ours, theirs));
                    }
                }
            }
        }
        let nl = if self.crlf { "\r\n" } else { "\n" };
        let mut s = lines.join(nl);
        if self.trailing_newline {
            s.push_str(nl);
        }
        s
    }
}

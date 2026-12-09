//! Lane assignment for the commit graph.

use crate::git::CommitInfo;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pos {
    Top,
    Center,
    Bottom,
}

#[derive(Clone, Copy, Debug)]
pub struct Edge {
    pub from_lane: usize,
    pub from: Pos,
    pub to_lane: usize,
    pub to: Pos,
    pub color: usize,
}

#[derive(Clone, Debug, Default)]
pub struct GraphRow {
    pub lane: usize,
    pub color: usize,
    pub edges: Vec<Edge>,
    pub width: usize,
}

/// Incremental lane assignment: commits arrive in batches (children before parents) and
/// lanes that wait for a parent not yet loaded simply continue to the bottom.
#[derive(Default)]
pub struct GraphBuilder {
    // Each lane holds the hash it is waiting for, plus a stable color index.
    lanes: Vec<Option<(String, usize)>>,
    next_color: usize,
    /// Filtered history (author, path, date): parents are mostly not part of the list,
    /// so the rows are drawn as one straight line instead.
    linear: bool,
    rows_built: usize,
}

impl GraphBuilder {
    pub fn new(linear: bool) -> Self {
        GraphBuilder {
            linear,
            ..Default::default()
        }
    }

    pub fn push(&mut self, commits: &[CommitInfo], more_coming: bool) -> Vec<GraphRow> {
        if self.linear {
            let n = commits.len();
            let first = self.rows_built;
            self.rows_built += n;
            return (0..n)
                .map(|i| {
                    let mut edges = Vec::new();
                    if first + i > 0 {
                        edges.push(Edge {
                            from_lane: 0,
                            from: Pos::Top,
                            to_lane: 0,
                            to: Pos::Center,
                            color: 0,
                        });
                    }
                    if i + 1 < n || more_coming {
                        edges.push(Edge {
                            from_lane: 0,
                            from: Pos::Center,
                            to_lane: 0,
                            to: Pos::Bottom,
                            color: 0,
                        });
                    }
                    GraphRow {
                        lane: 0,
                        color: 0,
                        edges,
                        width: 1,
                    }
                })
                .collect();
        }
        let mut rows = Vec::with_capacity(commits.len());
        // Index of lanes by awaited hash keeps this linear even with hundreds of open lanes.
        let mut waiting_on: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, l) in self.lanes.iter().enumerate() {
            if let Some((h, _)) = l {
                waiting_on.entry(h.clone()).or_default().push(i);
            }
        }
        let lanes = &mut self.lanes;
        for commit in commits {
            let mut edges = Vec::new();
            let mut waiting = waiting_on.remove(&commit.hash).unwrap_or_default();
            waiting.sort_unstable();

            let (lane, color) = if let Some(&first) = waiting.first() {
                (first, lanes[first].as_ref().map(|l| l.1).unwrap_or(0))
            } else {
                let free = lanes
                    .iter()
                    .position(|l| l.is_none())
                    .unwrap_or(lanes.len());
                if free == lanes.len() {
                    lanes.push(None);
                }
                let c = self.next_color;
                self.next_color += 1;
                (free, c)
            };

            // Lines entering from the top.
            for (i, l) in lanes.iter().enumerate() {
                if let Some((h, c)) = l {
                    if *h == commit.hash {
                        edges.push(Edge {
                            from_lane: i,
                            from: Pos::Top,
                            to_lane: lane,
                            to: Pos::Center,
                            color: *c,
                        });
                    } else {
                        edges.push(Edge {
                            from_lane: i,
                            from: Pos::Top,
                            to_lane: i,
                            to: Pos::Bottom,
                            color: *c,
                        });
                    }
                }
            }
            for &w in &waiting {
                lanes[w] = None;
            }

            for (pi, parent) in commit.parents.iter().enumerate() {
                let existing = waiting_on.get(parent).and_then(|v| v.iter().min().copied());
                if pi == 0 {
                    // Continue in our own lane unless another lane already waits for the parent.
                    if let Some(existing) = existing {
                        edges.push(Edge {
                            from_lane: lane,
                            from: Pos::Center,
                            to_lane: existing,
                            to: Pos::Bottom,
                            color,
                        });
                    } else {
                        lanes[lane] = Some((parent.clone(), color));
                        waiting_on.entry(parent.clone()).or_default().push(lane);
                        edges.push(Edge {
                            from_lane: lane,
                            from: Pos::Center,
                            to_lane: lane,
                            to: Pos::Bottom,
                            color,
                        });
                    }
                } else if let Some(existing) = existing {
                    let c = lanes[existing].as_ref().map(|l| l.1).unwrap_or(color);
                    edges.push(Edge {
                        from_lane: lane,
                        from: Pos::Center,
                        to_lane: existing,
                        to: Pos::Bottom,
                        color: c,
                    });
                } else {
                    let free = lanes
                        .iter()
                        .position(|l| l.is_none())
                        .unwrap_or(lanes.len());
                    if free == lanes.len() {
                        lanes.push(None);
                    }
                    let c = self.next_color;
                    self.next_color += 1;
                    lanes[free] = Some((parent.clone(), c));
                    waiting_on.entry(parent.clone()).or_default().push(free);
                    edges.push(Edge {
                        from_lane: lane,
                        from: Pos::Center,
                        to_lane: free,
                        to: Pos::Bottom,
                        color: c,
                    });
                }
            }

            while matches!(lanes.last(), Some(None)) {
                lanes.pop();
            }
            let width = edges
                .iter()
                .map(|e| e.from_lane.max(e.to_lane) + 1)
                .max()
                .unwrap_or(1)
                .max(lane + 1);
            rows.push(GraphRow {
                lane,
                color,
                edges,
                width,
            });
        }
        self.rows_built += commits.len();
        rows
    }
}

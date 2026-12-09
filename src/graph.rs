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

/// Compute one `GraphRow` per commit. Commits must be in topological/date order
/// (children before parents), which `git log --date-order` guarantees.
pub fn layout(commits: &[CommitInfo]) -> Vec<GraphRow> {
    // Each lane holds the hash it is waiting for, plus a stable color index.
    let mut lanes: Vec<Option<(String, usize)>> = Vec::new();
    let mut next_color = 0usize;
    let mut rows = Vec::with_capacity(commits.len());
    let known: HashMap<&str, ()> = commits.iter().map(|c| (c.hash.as_str(), ())).collect();

    for commit in commits {
        let mut edges = Vec::new();
        // Lanes waiting for this commit.
        let waiting: Vec<usize> = lanes
            .iter()
            .enumerate()
            .filter_map(|(i, l)| match l {
                Some((h, _)) if *h == commit.hash => Some(i),
                _ => None,
            })
            .collect();

        let (lane, color) = if let Some(&first) = waiting.first() {
            (first, lanes[first].as_ref().unwrap().1)
        } else {
            let free = lanes.iter().position(|l| l.is_none()).unwrap_or(lanes.len());
            if free == lanes.len() {
                lanes.push(None);
            }
            let c = next_color;
            next_color += 1;
            (free, c)
        };

        // Lines entering from the top.
        for (i, l) in lanes.iter().enumerate() {
            if let Some((h, c)) = l {
                if *h == commit.hash {
                    edges.push(Edge { from_lane: i, from: Pos::Top, to_lane: lane, to: Pos::Center, color: *c });
                } else {
                    edges.push(Edge { from_lane: i, from: Pos::Top, to_lane: i, to: Pos::Bottom, color: *c });
                }
            }
        }
        for &w in &waiting {
            lanes[w] = None;
        }

        // Parents.
        let parents: Vec<&String> = commit
            .parents
            .iter()
            .filter(|p| known.contains_key(p.as_str()))
            .collect();
        for (pi, parent) in parents.iter().enumerate() {
            if pi == 0 {
                // Continue in our own lane unless another lane already waits for the parent.
                if let Some(existing) = lanes
                    .iter()
                    .position(|l| matches!(l, Some((h, _)) if h == *parent))
                {
                    edges.push(Edge { from_lane: lane, from: Pos::Center, to_lane: existing, to: Pos::Bottom, color });
                } else {
                    lanes[lane] = Some(((*parent).clone(), color));
                    edges.push(Edge { from_lane: lane, from: Pos::Center, to_lane: lane, to: Pos::Bottom, color });
                }
            } else if let Some(existing) = lanes
                .iter()
                .position(|l| matches!(l, Some((h, _)) if h == *parent))
            {
                let c = lanes[existing].as_ref().unwrap().1;
                edges.push(Edge { from_lane: lane, from: Pos::Center, to_lane: existing, to: Pos::Bottom, color: c });
            } else {
                let free = lanes.iter().position(|l| l.is_none()).unwrap_or(lanes.len());
                if free == lanes.len() {
                    lanes.push(None);
                }
                let c = next_color;
                next_color += 1;
                lanes[free] = Some(((*parent).clone(), c));
                edges.push(Edge { from_lane: lane, from: Pos::Center, to_lane: free, to: Pos::Bottom, color: c });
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
        rows.push(GraphRow { lane, color, edges, width });
    }
    rows
}

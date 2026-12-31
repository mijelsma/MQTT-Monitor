use super::*;
use std::collections::{HashMap, VecDeque};

#[derive(Default, Debug)]
pub(super) struct Branch {
    pub path: String,
    pub label: String,
    pub stats: TrafficStats,
    pub children: Vec<usize>,
    pub other: bool,
    pub id: Option<u32>,
}

pub(super) fn under(path: &str, parent: &str) -> bool {
    path == parent
        || path
            .strip_prefix(parent)
            .is_some_and(|s| s.starts_with('/'))
}

#[derive(Default)]
struct Group<'a> {
    rows: Vec<(&'a TrafficRow, Option<&'a str>)>,
    stats: TrafficStats,
    id: Option<u32>,
}

// Split only the branches that will be displayed. The temporary row references
// move down the queue, so long topic paths don't require a second full trie.
pub(super) fn project(
    data: &TrafficSnapshot,
    broker: &str,
    focus: Option<&str>,
    depth: usize,
    budget: usize,
    fanout: usize,
) -> Vec<Branch> {
    let root = Branch {
        path: focus.unwrap_or_default().into(),
        label: focus
            .map_or(broker, |v| {
                crate::topic_tree::level_label(v.rsplit('/').next().unwrap_or(v))
            })
            .into(),
        stats: data.total,
        id: focus.and_then(|path| {
            data.rows
                .iter()
                .find(|r| r.path.as_ref() == path)
                .map(|r| r.id)
        }),
        ..Default::default()
    };
    let rows = data
        .rows
        .iter()
        .filter_map(|row| {
            let suffix = match focus {
                None => row.path.as_ref(),
                Some(path) => row.path.strip_prefix(path)?.strip_prefix('/')?,
            };
            Some((row, Some(suffix)))
        })
        .collect::<Vec<_>>();
    let mut nodes = vec![root];
    let mut queue = VecDeque::from([(0, 0, rows)]);
    while let Some((parent, level, rows)) = queue.pop_front() {
        if level >= depth || nodes.len() >= budget {
            break;
        }
        let mut groups = HashMap::<&str, Group>::new();
        for (row, suffix) in rows {
            let Some(suffix) = suffix else {
                continue;
            };
            let (part, next) = suffix
                .split_once('/')
                .map_or((suffix, None), |(s, t)| (s, Some(t)));
            let group = groups.entry(part).or_default();
            group.stats.merge(&row.stats);
            if next.is_none() {
                group.id = Some(row.id);
            } else {
                group.rows.push((row, next));
            }
        }
        let cap = fanout.min(budget - nodes.len());
        let mut groups: Vec<_> = groups.into_iter().collect();
        let other = if groups.len() > cap {
            // Reserve one slot for hidden siblings; alphabetical order is independent of live rate.
            groups.select_nth_unstable_by(cap - 1, |a, b| {
                b.1.stats
                    .messages
                    .cmp(&a.1.stats.messages)
                    .then_with(|| a.0.cmp(b.0))
            });
            let mut stats = TrafficStats::default();
            for (_, group) in groups.drain(cap - 1..) {
                stats.merge(&group.stats);
            }
            Some(stats)
        } else {
            None
        };
        groups.sort_unstable_by_key(|g| g.0);
        for (part, group) in groups {
            let i = nodes.len();
            nodes[parent].children.push(i);
            let path = if parent == 0 && focus.is_none() {
                part.to_owned()
            } else {
                format!("{}/{}", nodes[parent].path, part)
            };
            nodes.push(Branch {
                path,
                label: crate::topic_tree::level_label(part).into(),
                stats: group.stats,
                id: group.id,
                ..Default::default()
            });
            if !group.rows.is_empty() && level + 1 < depth {
                queue.push_back((i, level + 1, group.rows));
            }
        }
        if let Some(stats) = other {
            let i = nodes.len();
            nodes[parent].children.push(i);
            nodes.push(Branch {
                path: nodes[parent].path.clone(),
                label: "Other".into(),
                stats,
                other: true,
                ..Default::default()
            });
        }
    }
    nodes
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> TrafficSnapshot {
        let mut data = TrafficSnapshot::default();
        for (i, path) in ["a", "a/b", "a/b/c", "a//d", "a/bb", "z", "/test"]
            .into_iter()
            .enumerate()
        {
            let stats = TrafficStats {
                topics: 1,
                messages: i as u64 + 1,
                bytes: 10,
                ..Default::default()
            };
            data.total.merge(&stats);
            data.rows.push(TrafficRow {
                id: i as u32,
                path: path.into(),
                stats,
                ..Default::default()
            });
        }
        data
    }
    #[test]
    fn tree_preserves_empty_levels_exact_topics_and_prefix_boundaries() {
        let data = sample();
        let tree = project(&data, "B", None, 6, 50, 12);
        assert!(tree.iter().any(|b| b.path == "a/" && b.label == "/"));
        let focused = project(&data, "B", Some("a/"), 6, 50, 12);
        assert_eq!(focused[0].label, "/");
        assert_eq!(focused[1].path, "a//d");
        assert!(tree.iter().any(|b| b.path == "a//d" && b.id == Some(3)));
        assert!(tree.iter().any(|b| b.path == "/test" && b.id == Some(6)));
        assert_eq!(
            tree.iter().find(|n| n.path == "a").unwrap().stats.messages,
            15
        );
        assert_eq!(
            tree.iter()
                .find(|n| n.path == "a/b")
                .unwrap()
                .stats
                .messages,
            5
        );
        assert!(!under("a/bb", "a/b"));
    }
    #[test]
    fn overflow_preserves_totals_and_respects_budget() {
        let data = sample();
        let tree = project(&data, "B", None, 3, 3, 2);
        assert_eq!(tree.len(), 3);
        assert!(tree.last().unwrap().other);
        assert_eq!(
            tree[1].stats.messages + tree[2].stats.messages,
            data.total.messages
        );
    }
}

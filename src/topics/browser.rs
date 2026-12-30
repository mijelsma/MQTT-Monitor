use std::sync::Arc;

use super::{MAX_OUTLINE_ROWS, TopicStore, payload_preview};
use crate::topic_query::TopicQuery;
use crate::{
    BrowserOptions, ConnectionState, MatchMode, MonitorSnapshot, OutlineRequest, SearchScope,
};

const PREVIEW_SCALARS: usize = 512;

#[derive(Clone)]
pub struct TopicOutlineRow {
    pub id: u32,
    pub depth: u32,
    pub label: Arc<str>,
    pub expanded: bool,
    pub has_children: bool,
}

pub struct LiveTopicRow {
    pub id: u32,
    pub topics: u32,
    pub messages: u64,
    pub preview: Option<String>,
    pub activity_ms: u64,
}

pub struct TopicWindow {
    pub index: Arc<[TopicOutlineRow]>,
    pub snapshot: MonitorSnapshot,
    /// Unique topics matching the active search, across all branches and viewports.
    pub matching_topics: Option<u32>,
    pub start: usize,
    pub rows: Vec<LiveTopicRow>,
}

/// Caches stable row identities for a single session. Only the viewport's
/// rows carry mutable counts and payload previews across to the desktop.
#[derive(Default)]
pub struct TopicBrowser {
    key: Option<OutlineKey>,
    filter: Option<TopicFilter>,
    index: Arc<[TopicOutlineRow]>,
    last_window: Option<(usize, usize)>,
}

#[derive(PartialEq, Eq)]
struct OutlineKey {
    filter: FilterKey,
    expanded: Vec<u32>,
    expand_all: bool,
}

#[derive(PartialEq, Eq)]
struct FilterKey {
    source: u64,
    topology: u64,
    query: String,
    scope: SearchScope,
    match_mode: MatchMode,
}

#[derive(Clone, Copy, Default)]
struct Activity {
    messages: u64,
    last_received: u64,
}

#[derive(Clone, Default)]
struct TopicMatch {
    topics: u32,
    own_topic: bool,
    activity: Activity,
}

struct PartialBranch {
    id: usize,
    children: Vec<usize>,
}

/// Payload searches revisit topics whose latest payload changed since the
/// previous projection. Fully matched branches reuse the store's counters.
struct TopicFilter {
    query: TopicQuery,
    matching_topics: u32,
    matches: Vec<TopicMatch>,
    partial_branches: Vec<PartialBranch>,
    activity_revision: Option<u64>,
    payload_sequence: u64,
}

impl TopicBrowser {
    pub(crate) fn snapshot(
        &mut self,
        store: &TopicStore,
        revision: u64,
        connection: ConnectionState,
        notice: Option<String>,
        request: OutlineRequest,
        options: BrowserOptions,
    ) -> Option<TopicWindow> {
        let key = OutlineKey {
            filter: FilterKey {
                source: store.source,
                topology: store.topology,
                query: request.query,
                scope: options.scope,
                match_mode: options.match_mode,
            },
            expanded: request.expanded,
            expand_all: options.expand_all,
        };
        let mut rebuild = self.key.as_ref() != Some(&key);
        let window = (
            request.offset as usize,
            request.limit.clamp(1, MAX_OUTLINE_ROWS) as usize,
        );
        if !rebuild && request.since_revision == Some(revision) && self.last_window == Some(window)
        {
            return None;
        }
        let filter_changed = self.key.as_ref().is_none_or(|old| old.filter != key.filter);
        if filter_changed {
            self.filter = TopicQuery::new(&key.filter.query, options)
                .map(|query| TopicFilter::new(store, query));
        } else if let Some(filter) = &mut self.filter {
            rebuild |= filter.refresh_membership(store);
        }
        if rebuild {
            let includes = |id| {
                self.filter
                    .as_ref()
                    .is_none_or(|filter| filter.matches[id as usize].topics > 0)
            };
            self.index = store
                .outline(&key.expanded, options.expand_all, includes)
                .map(|mut row| {
                    if let Some(filter) = &self.filter {
                        let entry = &filter.matches[row.id as usize];
                        row.has_children = entry.topics > u32::from(entry.own_topic);
                        row.expanded &= row.has_children;
                    }
                    row
                })
                .collect::<Vec<_>>()
                .into();
            self.key = Some(key);
        }
        if let Some(filter) = &mut self.filter {
            filter.refresh_activity(store, revision);
        }
        self.last_window = Some(window);
        let (offset, limit) = window;
        let start = offset.min(self.index.len().saturating_sub(limit));
        let end = (start + limit).min(self.index.len());
        let rows = self.index[start..end]
            .iter()
            .map(|entry| {
                let node = &store.nodes[entry.id as usize];
                let (topics, activity) = self.filter.as_ref().map_or_else(
                    || (node.topics, Activity::subtree(node)),
                    |filter| {
                        let id = entry.id as usize;
                        (filter.matches[id].topics, filter.activity(store, id))
                    },
                );
                LiveTopicRow {
                    id: entry.id,
                    topics,
                    messages: activity.messages,
                    preview: node
                        .current()
                        .and_then(|message| message.payload.as_deref())
                        .map(topic_preview),
                    activity_ms: activity.last_received,
                }
            })
            .collect();
        Some(TopicWindow {
            index: self.index.clone(),
            snapshot: store.view_snapshot(revision, connection, notice, Vec::new(), false),
            matching_topics: self.filter.as_ref().map(|filter| filter.matching_topics),
            start,
            rows,
        })
    }
}

impl TopicFilter {
    fn new(store: &TopicStore, query: TopicQuery) -> Self {
        let mut filter = Self {
            query,
            matching_topics: 0,
            matches: vec![TopicMatch::default(); store.nodes.len()],
            partial_branches: Vec::new(),
            activity_revision: None,
            payload_sequence: store.sequence,
        };
        for (topic, id) in &store.topics {
            let node = &store.nodes[*id as usize];
            if filter.matches_topic(topic, node) {
                filter.set_member(store, *id, true);
            }
        }
        filter.rebuild_partial_branches(store);
        filter
    }

    fn matches_topic(&self, topic: &str, node: &super::Node) -> bool {
        if node.cleared {
            return false;
        }
        let preview = if self.query.includes_preview() {
            node.message
                .as_ref()
                .and_then(|message| message.payload.as_deref())
                .map(topic_preview)
        } else {
            None
        };
        self.query.matches(topic, preview.as_deref())
    }

    fn refresh_membership(&mut self, store: &TopicStore) -> bool {
        if !self.query.includes_preview() || self.payload_sequence == store.sequence {
            return false;
        }
        let mut changed = false;
        for (index, node) in store.nodes.iter().enumerate() {
            // Eviction also advances the message revision, even if its sequence stays the same.
            if node
                .message
                .as_ref()
                .is_some_and(|message| message.revision > self.payload_sequence)
                && let Some(topic) = node.topic.as_deref()
            {
                let matches = self.matches_topic(topic, node);
                if matches != self.matches[index].own_topic {
                    self.set_member(store, index as u32, matches);
                    changed = true;
                }
            }
        }
        self.payload_sequence = store.sequence;
        if changed {
            self.rebuild_partial_branches(store);
            self.activity_revision = None;
        }
        changed
    }

    fn set_member(&mut self, store: &TopicStore, id: u32, matches: bool) {
        self.matches[id as usize].own_topic = matches;
        if matches {
            self.matching_topics += 1;
        } else {
            self.matching_topics -= 1;
        }
        let mut ancestor = id;
        while ancestor != 0 {
            let entry = &mut self.matches[ancestor as usize];
            if matches {
                entry.topics += 1;
            } else {
                entry.topics -= 1;
            }
            ancestor = store.nodes[ancestor as usize].parent;
        }
    }

    fn rebuild_partial_branches(&mut self, store: &TopicStore) {
        // IDs are assigned in parent-first order. Reversing this traversal
        // lets ancestor totals read their children's already refreshed stats.
        self.partial_branches = self
            .matches
            .iter()
            .enumerate()
            .rev()
            .filter(|(id, entry)| entry.topics != 0 && entry.topics < store.nodes[*id].topics)
            .map(|(id, _)| PartialBranch {
                id,
                children: store.nodes[id]
                    .children
                    .values()
                    .map(|&child| child as usize)
                    .filter(|&child| self.matches[child].topics != 0)
                    .collect(),
            })
            .collect();
    }

    fn refresh_activity(&mut self, store: &TopicStore, revision: u64) {
        if self.activity_revision == Some(revision) {
            return;
        }
        for branch in &self.partial_branches {
            let node = &store.nodes[branch.id];
            let mut activity = if self.matches[branch.id].own_topic {
                Activity {
                    messages: node.own_messages,
                    last_received: node
                        .message
                        .as_ref()
                        .map_or(0, |message| message.received_at_ms),
                }
            } else {
                Activity::default()
            };
            for &child in &branch.children {
                let child = self.activity(store, child);
                activity.messages += child.messages;
                activity.last_received = activity.last_received.max(child.last_received);
            }
            self.matches[branch.id].activity = activity;
        }
        self.activity_revision = Some(revision);
    }

    fn activity(&self, store: &TopicStore, id: usize) -> Activity {
        let node = &store.nodes[id];
        let entry = &self.matches[id];
        if entry.topics == node.topics {
            Activity::subtree(node)
        } else {
            entry.activity
        }
    }
}

impl Activity {
    fn subtree(node: &super::Node) -> Self {
        Self {
            messages: node.messages,
            last_received: node.activity_ms,
        }
    }
}

fn topic_preview(bytes: &[u8]) -> String {
    use std::fmt::Write as _;

    // A Unicode scalar takes at most four bytes. Decoding a bounded prefix
    // also keeps the binary preview from processing an entire packet.
    let length = bytes.len().min(PREVIEW_SCALARS * 4);
    let (decoded, _) = payload_preview(&bytes[..length], length < bytes.len());
    let visible = decoded.len().min(PREVIEW_SCALARS);
    if decoded.as_bytes()[..visible]
        .iter()
        .all(|byte| byte.is_ascii_graphic() || *byte == b' ')
    {
        let clipped = length < bytes.len() || visible < decoded.len();
        if clipped {
            let end = visible.min(PREVIEW_SCALARS - 1);
            let mut preview = String::with_capacity(end + '…'.len_utf8());
            preview.push_str(&decoded[..end]);
            preview.push('…');
            return preview;
        }
        return decoded.into_owned();
    }

    let decoded = super::without_sgr(decoded);
    let mut preview = String::new();
    let mut remaining = PREVIEW_SCALARS;
    let mut last_scalar_start = 0;
    let mut clipped = length < bytes.len();
    for scalar in decoded.chars() {
        let escaped = match scalar {
            '\t' => Some("\\t"),
            '\r' => Some("\\r"),
            '\n' | '\u{2028}' | '\u{2029}' => Some("\\n"),
            '\u{FFFD}' => Some("\\uFFFD"),
            _ => None,
        };
        let size = escaped.map_or_else(|| if scalar.is_control() { 4 } else { 1 }, str::len);
        if size > remaining {
            clipped = true;
            break;
        }
        remaining -= size;
        last_scalar_start = preview.len();
        if let Some(escaped) = escaped {
            preview.push_str(escaped);
        } else if scalar.is_control() {
            write!(preview, "\\x{:02X}", u32::from(scalar)).expect("writing to String cannot fail");
        } else {
            preview.push(scalar);
        }
    }
    if clipped {
        if remaining == 0 {
            preview.truncate(last_scalar_start);
        }
        preview.push('…');
    }
    preview
}

#[cfg(test)]
mod tests {
    use bytes::Bytes;

    use super::*;
    use crate::{QoS, SearchScope};

    fn ingest(store: &mut TopicStore, topic: &str, payload: impl Into<Bytes>) {
        store.ingest(topic, payload.into(), QoS::AtMostOnce, false);
    }

    fn request(query: &str, offset: u32) -> OutlineRequest {
        OutlineRequest {
            query: query.into(),
            expanded: vec![],
            offset,
            limit: 32,
            since_revision: None,
        }
    }

    fn browse(
        browser: &mut TopicBrowser,
        store: &TopicStore,
        request: OutlineRequest,
        options: BrowserOptions,
    ) -> TopicWindow {
        browser
            .snapshot(
                store,
                store.sequence,
                ConnectionState::Connected,
                None,
                request,
                options,
            )
            .expect("a new viewport")
    }

    #[test]
    fn clearing_a_retained_topic_prunes_only_empty_branches_and_survives_echoes() {
        let mut store = TopicStore::default();
        let topic = "lab//target";
        let mut browser = TopicBrowser::default();
        let options = BrowserOptions {
            expand_all: true,
            ..Default::default()
        };
        store.ingest(topic, Bytes::from_static(b"old"), QoS::AtLeastOnce, true);
        let id = store.topics[topic];
        ingest(&mut store, "lab/other", "sibling");
        let before = browse(&mut browser, &store, request("", 0), options);
        assert_eq!(before.index.len(), 4);
        assert!(store.is_current_retained(id, 1, topic));
        store.hide_cleared_topic(topic);
        store.hide_cleared_topic(topic);
        assert!(!store.is_current_retained(id, 1, topic));
        let hidden = browse(&mut browser, &store, request("", 0), options);
        assert_eq!(hidden.snapshot.topics, 1);
        assert_eq!(hidden.index.len(), 2);
        assert_eq!(hidden.index[1].label.as_ref(), "other");
        assert_eq!((hidden.rows[0].topics, hidden.rows[0].messages), (1, 1));
        assert!(store.detail(id, None).is_none());
        for retain in [false, true] {
            store.ingest(topic, Bytes::new(), QoS::AtLeastOnce, retain);
            let result = browse(&mut browser, &store, request("target", 0), options);
            assert!(result.index.is_empty());
            assert_eq!(result.matching_topics, Some(0));
        }
        ingest(&mut store, topic, "new");
        let after = browse(&mut browser, &store, request("", 0), options);
        assert_eq!(after.snapshot.topics, 2);
        assert_eq!(after.index.len(), 4);
        assert_eq!(store.topics[topic], id);
        assert_eq!(store.payload(id, 1).unwrap().as_ref(), b"old");
        assert_eq!(after.rows[0].messages, 3);
    }

    #[test]
    fn cleared_parent_stays_as_a_folder_only_while_it_has_visible_children() {
        let mut store = TopicStore::default();
        let options = BrowserOptions {
            expand_all: true,
            ..Default::default()
        };
        let mut browser = TopicBrowser::default();
        for path in ["a", "a/b"] {
            store.ingest(path, Bytes::from_static(b"stored"), QoS::AtLeastOnce, true);
        }
        store.hide_cleared_topic("a");
        let view = browse(&mut browser, &store, request("", 0), options);
        assert_eq!(view.index.len(), 2);
        assert!(view.index[0].has_children);
        assert!(view.rows[0].preview.is_none());
        assert_eq!(view.rows[0].topics, 1);
        assert_eq!(view.rows[0].messages, 1);
        store.hide_cleared_topic("a/b");
        let empty = browse(&mut browser, &store, request("", 0), options);
        assert!(empty.index.is_empty());
        assert_eq!(empty.snapshot.topics, 0);
        ingest(&mut store, "a", "again");
        let leaf = browse(&mut browser, &store, request("", 0), options);
        assert_eq!(leaf.index.len(), 1);
        assert!(!leaf.index[0].has_children);
        ingest(&mut store, "other", Bytes::new());
        assert_eq!(
            browse(&mut browser, &store, request("", 0), options)
                .snapshot
                .topics,
            2
        );
    }

    #[test]
    fn scroll_projects_live_rows_beyond_the_first_thousand() {
        let mut store = TopicStore::default();
        for index in 0..2_000 {
            ingest(&mut store, &format!("lab/device-{index:04}"), "ready");
        }
        let mut browser = TopicBrowser::default();
        let options = BrowserOptions {
            expand_all: true,
            ..Default::default()
        };
        let top = browse(&mut browser, &store, request("", 0), options);
        assert_eq!(top.index.len(), 2_001);
        assert_eq!(top.rows[0].topics, 2_000);
        let mut distant = request("", 1_101);
        distant.since_revision = Some(store.sequence);
        let far = browse(&mut browser, &store, distant, options);
        assert_eq!(far.start, 1_101);
        assert_eq!(far.rows.len(), 32);
        assert_eq!(&*far.index[far.start].label, "device-1100");
        assert!(Arc::ptr_eq(&top.index, &far.index));
        let id = far.index[far.start].id;
        assert_eq!(store.topic_path(id).as_deref(), Some("lab/device-1100"));

        ingest(&mut store, "lab/device-1100", "latest");
        let updated = browse(&mut browser, &store, request("", 1_101), options);
        assert!(Arc::ptr_eq(&far.index, &updated.index));
        assert_eq!(updated.rows[0].id, id);
        assert_eq!(updated.rows[0].messages, 2);
        assert_eq!(updated.rows[0].preview.as_deref(), Some("latest"));
        assert!(updated.rows[0].activity_ms > 0);

        let filtered = browse(&mut browser, &store, request("device-1", 1_101), options);
        assert_eq!(filtered.rows.len(), 32);
        assert_eq!(filtered.matching_topics, Some(1_000));
    }

    #[test]
    fn filtered_badges_count_only_matching_topics_with_independent_folding() {
        let mut store = TopicStore::default();
        ingest(&mut store, "lab/room", "prefix has its own update");
        ingest(&mut store, "lab/room/humidity", "find me");
        ingest(&mut store, "lab/room/humidity", "find me again");
        ingest(&mut store, "lab/room/temperature", "current value");
        let mut browser = TopicBrowser::default();
        let options = BrowserOptions {
            expand_all: true,
            ..Default::default()
        };
        let filtered = browse(&mut browser, &store, request("humidity", 0), options);
        assert_eq!(filtered.snapshot.topics, 3);
        assert_eq!(filtered.matching_topics, Some(1));
        assert_eq!(filtered.index.len(), 3);
        assert!(filtered.index[1].expanded);
        assert_eq!(filtered.rows[0].topics, 1);
        assert_eq!(filtered.rows[1].messages, 2);

        let mut folded = request("humidity", 0);
        folded.expanded.push(filtered.index[1].id);
        let filtered = browse(&mut browser, &store, folded, options);
        assert_eq!(filtered.matching_topics, Some(1));
        assert_eq!(filtered.index.len(), 2);
        assert!(!filtered.index[1].expanded);
        assert_eq!(filtered.rows[0].messages, 2);
        assert_eq!(
            store.topic_path(filtered.index[1].id).as_deref(),
            Some("lab/room")
        );

        let payload_only = BrowserOptions {
            expand_all: true,
            scope: SearchScope::PayloadPreview,
            ..Default::default()
        };
        let prefix = browse(&mut browser, &store, request("prefix", 0), payload_only);
        assert_eq!(prefix.index.len(), 2);
        assert!(!prefix.index[1].has_children);
        assert_eq!(prefix.rows[1].messages, 1);
        let normal = browse(&mut browser, &store, request("", 0), options);
        assert_eq!(normal.matching_topics, None);
        assert_eq!(normal.rows[0].messages, 4);
        assert_eq!(normal.rows[0].topics, 3);
    }

    #[test]
    fn topic_search_reuses_membership_while_partial_branch_activity_changes() {
        let mut store = TopicStore::default();
        ingest(&mut store, "lab/room", "prefix has its own update");
        ingest(&mut store, "lab/room/selected", "one");
        ingest(&mut store, "lab/room/hidden", "outside the filter");
        let mut browser = TopicBrowser::default();
        let options = BrowserOptions {
            expand_all: true,
            ..Default::default()
        };
        let before = browse(&mut browser, &store, request("selected", 0), options);
        assert_eq!(before.rows[1].messages, 1);
        ingest(&mut store, "lab/room/selected", "two");
        ingest(&mut store, "lab/room/hidden", "still outside");
        let after = browse(&mut browser, &store, request("selected", 0), options);
        assert!(Arc::ptr_eq(&before.index, &after.index));
        assert_eq!(after.rows[0].messages, 2);
        assert_eq!(after.rows[1].messages, 2);
        assert_eq!(after.rows[2].preview.as_deref(), Some("two"));
    }

    #[test]
    fn payload_search_changes_membership_after_an_update_to_an_existing_topic() {
        let mut store = TopicStore::default();
        ingest(&mut store, "lab/room", "offline");
        let mut browser = TopicBrowser::default();
        let options = BrowserOptions {
            expand_all: true,
            scope: SearchScope::PayloadPreview,
            ..Default::default()
        };
        let before = browse(&mut browser, &store, request("online", 0), options);
        assert!(before.index.is_empty());
        assert_eq!(before.matching_topics, Some(0));
        ingest(&mut store, "lab/room", "online");
        let after = browse(&mut browser, &store, request("online", 0), options);
        assert_eq!(after.matching_topics, Some(1));
        assert_eq!(after.rows[0].messages, 2);
        assert_eq!(after.rows[1].preview.as_deref(), Some("online"));

        ingest(&mut store, "lab/room", "online again");
        let same_membership = browse(&mut browser, &store, request("online", 0), options);
        assert!(Arc::ptr_eq(&after.index, &same_membership.index));
        assert_eq!(same_membership.rows[0].messages, 3);

        ingest(&mut store, "lab/room", "offline again");
        let removed = browse(&mut browser, &store, request("online", 0), options);
        assert!(removed.index.is_empty());
        assert_eq!(removed.matching_topics, Some(0));
    }

    #[test]
    fn payload_search_invalidates_matches_after_eviction_without_topology_change() {
        let mut store = TopicStore {
            payload_budget: 16,
            ..TopicStore::default()
        };
        ingest(&mut store, "lab/match", "online");
        ingest(&mut store, "lab/other", "idle");
        let mut browser = TopicBrowser::default();
        let options = BrowserOptions {
            expand_all: true,
            scope: SearchScope::PayloadPreview,
            ..Default::default()
        };
        let before = browse(&mut browser, &store, request("online", 0), options);
        assert_eq!(before.index.len(), 2);

        let topology = store.topology;
        ingest(&mut store, "lab/other", "0123456789abcdef");
        assert_eq!(store.topology, topology);
        let after = browse(&mut browser, &store, request("online", 0), options);
        assert!(after.index.is_empty());
    }

    #[test]
    fn cache_does_not_reuse_row_ids_between_sessions_or_after_clear() {
        let mut browser = TopicBrowser::default();
        let mut one = TopicStore::default();
        let mut two = TopicStore::default();
        ingest(&mut one, "old", "1");
        ingest(&mut two, "new", "2");
        let first = browse(
            &mut browser,
            &one,
            request("", 0),
            BrowserOptions::default(),
        );
        let next = browse(
            &mut browser,
            &two,
            request("", 0),
            BrowserOptions::default(),
        );
        assert_eq!(&*next.index[0].label, "new");
        assert!(!Arc::ptr_eq(&first.index, &next.index));
        two.clear();
        let cleared = browse(
            &mut browser,
            &two,
            request("", 0),
            BrowserOptions::default(),
        );
        assert!(cleared.index.is_empty());
    }

    #[test]
    fn tree_preview_is_single_line_and_bounded_for_large_payloads() {
        assert_eq!(topic_preview(b"\x1b[32m[I]\x1b[0m ready"), "[I] ready");
        let mut value = String::from("first\nsecond\tthird\r\u{2028}");
        value.push_str(&"🌡".repeat(12_000));
        let preview = topic_preview(value.as_bytes());
        assert!(preview.starts_with("first\\nsecond\\tthird\\r\\n"));
        assert_eq!(preview.chars().count(), 512);
        assert!(preview.ends_with('…'));
        let binary = topic_preview(&vec![0xff; 32 * 1024]);
        assert!(binary.ends_with('…'));
        assert!(binary.chars().count() <= 512);
    }

    #[test]
    fn printable_preview_keeps_the_same_truncation_and_binary_fallback() {
        let prefix = "A".repeat(PREVIEW_SCALARS);
        assert_eq!(topic_preview(prefix.as_bytes()), prefix);
        assert_eq!(
            topic_preview(format!("{prefix}🌡").as_bytes()),
            format!("{}…", "A".repeat(PREVIEW_SCALARS - 1))
        );
        let mut binary = prefix.into_bytes();
        binary.push(0xff);
        assert!(topic_preview(&binary).starts_with("41 41"));
    }
}

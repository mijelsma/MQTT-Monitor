mod browser;
mod payload_order;

pub use browser::{LiveTopicRow, TopicBrowser, TopicOutlineRow, TopicWindow};

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use bytes::Bytes;
use payload_order::PayloadOrder;

use crate::topic_query::TopicQuery;
use crate::{BrowserOptions, ConnectionState, QoS, Subscription};

const MAX_TREE_NODES: usize = 100_000;
const _: () = assert!(MAX_TREE_NODES <= (1 << crate::traffic::ID_BITS));
const MAX_TOPIC_NAME_BYTES: usize = 16 * 1024 * 1024;
const PAYLOAD_BUDGET: usize = 64 * 1024 * 1024;
const ROW_PREVIEW_BYTES: usize = 96;
const DETAIL_PREVIEW_BYTES: usize = 8 * 1024;
const MAX_OUTLINE_ROWS: u32 = 1_000;
const HISTORY_BYTES: usize = 8 * 1024 * 1024;
// Keep sparse topics' history when a busy broker produces thousands of
// unrelated messages. The payload budget remains a separate hard bound.
const HISTORY_ENTRIES: usize = 100_000;
pub const MAX_OPEN_TOPIC_HISTORY: usize = 10_000;
const VISIBLE_HISTORY_ENTRIES: usize = Subscription::MAX_HISTORY;
const CHART_SAMPLE_LIMIT: usize = 80;
const CHART_PAYLOAD_LIMIT: usize = 64 * 1024;

type NodeId = u32;

#[derive(Clone)]
#[cfg_attr(feature = "apple", derive(uniffi::Record))]
pub struct OutlineRequest {
    pub query: String,
    pub expanded: Vec<u32>,
    pub offset: u32,
    pub limit: u32,
    pub since_revision: Option<u64>,
}

#[cfg_attr(feature = "apple", derive(uniffi::Record))]
pub struct MonitorSnapshot {
    pub revision: u64,
    pub connection: ConnectionState,
    pub notice: Option<String>,
    pub received: u64,
    pub topics: u32,
    pub untracked_messages: u64,
    pub buffered_bytes: u64,
    pub rows: Vec<TopicRow>,
    pub has_more: bool,
}

#[cfg_attr(feature = "apple", derive(uniffi::Record))]
pub struct TopicRow {
    pub id: u32,
    pub depth: u32,
    pub label: String,
    pub expanded: bool,
    pub has_children: bool,
    pub has_message: bool,
    pub messages: u64,
    pub topics: u32,
    pub preview: Option<String>,
}

#[cfg_attr(feature = "apple", derive(uniffi::Record))]
pub struct MessageDetail {
    pub revision: u64,
    pub sequence: u64,
    pub topic_sequence: u64,
    pub topic: String,
    pub received_at_ms: u64,
    pub payload_size: u64,
    pub qos: QoS,
    pub retained: bool,
    pub preview: Option<String>,
    pub payload_available: bool,
    pub binary: bool,
    pub truncated: bool,
}

#[cfg_attr(feature = "apple", derive(uniffi::Record))]
pub struct HistoryEntry {
    pub sequence: u64,
    pub topic_sequence: u64,
    pub received_at_ms: u64,
    pub payload_size: u64,
    pub qos: QoS,
    pub retained: bool,
}

#[cfg_attr(feature = "apple", derive(uniffi::Record))]
pub struct TopicHistory {
    pub revision: u64,
    pub entries: Vec<HistoryEntry>,
}

pub struct HistoryPreview {
    pub revision: u64,
    pub visible_limit: usize,
    pub entries: Vec<HistoryPreviewEntry>,
}

pub struct HistoryPreviewEntry {
    pub message: HistoryEntry,
    pub preview: Option<String>,
    pub payload_available: bool,
}

/// Chronological updates for one open topic. Payloads share the existing history buffer.
pub struct TerminalEntry {
    pub sequence: u64,
    pub payload: Option<Bytes>,
    pub preview: Option<String>,
}

pub struct TerminalBatch {
    pub limit: usize,
    pub entries: Vec<TerminalEntry>,
}

pub struct TopicMessageStats {
    pub count: u64,
    pub average_interval_ms: Option<u64>,
}

#[cfg_attr(feature = "apple", derive(uniffi::Record))]
pub struct ChartSample {
    pub sequence: u64,
    pub received_at_ms: u64,
    pub payload: Option<Vec<u8>>,
}

#[derive(Clone)]
struct Message {
    revision: u64,
    sequence: u64,
    topic_sequence: u64,
    received_at_ms: u64,
    payload_size: usize,
    qos: QoS,
    retained: bool,
    payload: Option<Bytes>,
    preview: Option<String>,
}

pub(crate) struct SelectedMessage {
    topic: Arc<str>,
    message: Message,
}

#[derive(Default)]
struct Node {
    parent: NodeId,
    label: Arc<str>,
    children: BTreeMap<String, NodeId>,
    topic: Option<Arc<str>>,
    message: Option<Message>,
    messages: u64,
    own_messages: u64,
    cleared: bool,
    history_limit: usize,
    activity_ms: u64,
    first_ms: u64,
    topics: u32,
}

impl Node {
    fn current(&self) -> Option<&Message> {
        self.message.as_ref().filter(|_| !self.cleared)
    }
}

static NEXT_STORE_ID: AtomicU64 = AtomicU64::new(1);

pub(crate) struct TopicStore {
    source: u64,
    nodes: Vec<Node>,
    topics: HashMap<Arc<str>, NodeId>,
    payload_order: PayloadOrder,
    name_bytes: usize,
    payload_bytes: usize,
    payload_budget: usize,
    subscriptions: Vec<Subscription>,
    open_topic: Option<(NodeId, usize)>,
    history: BTreeMap<u64, (NodeId, Message)>,
    topic_history: HashMap<NodeId, VecDeque<u64>>,
    history_payloads: BTreeSet<u64>,
    history_bytes: usize,
    history_byte_budget: usize,
    sequence: u64,
    topology: u64,
    pub(crate) traffic: crate::traffic::TrafficHistory,
    pub(crate) received: u64,
    pub(crate) untracked_messages: u64,
}

impl Default for TopicStore {
    fn default() -> Self {
        Self {
            source: NEXT_STORE_ID.fetch_add(1, Ordering::Relaxed),
            nodes: vec![Node::default()],
            topics: HashMap::new(),
            payload_order: PayloadOrder::default(),
            name_bytes: 0,
            payload_bytes: 0,
            payload_budget: PAYLOAD_BUDGET,
            subscriptions: Vec::new(),
            open_topic: None,
            history: BTreeMap::new(),
            topic_history: HashMap::new(),
            history_payloads: BTreeSet::new(),
            history_bytes: 0,
            history_byte_budget: HISTORY_BYTES,
            sequence: 0,
            topology: 0,
            traffic: Default::default(),
            received: 0,
            untracked_messages: 0,
        }
    }
}

impl TopicStore {
    pub(crate) fn with_subscriptions(subscriptions: Vec<Subscription>) -> Self {
        Self {
            subscriptions,
            ..Self::default()
        }
    }

    fn open_limit(&self, id: NodeId) -> usize {
        self.open_topic
            .filter(|(open, _)| *open == id)
            .map_or(0, |(_, limit)| limit)
    }

    fn visible_limit(&self, id: NodeId) -> usize {
        self.nodes.get(id as usize).map_or(0, |node| {
            node.history_limit
                .min(VISIBLE_HISTORY_ENTRIES)
                .max(self.open_limit(id))
        })
    }

    fn archive_limit(&self, id: NodeId) -> usize {
        self.nodes[id as usize]
            .history_limit
            .max(self.open_limit(id))
            .saturating_sub(1)
    }

    pub(crate) fn set_open_topic(&mut self, topic: Option<u32>, limit: usize) {
        let previous = self.open_topic.take();
        self.open_topic = topic
            .filter(|&id| limit > 0 && (id as usize) < self.nodes.len())
            .map(|id| (id, limit.min(MAX_OPEN_TOPIC_HISTORY)));
        if let Some((id, _)) = previous {
            let keep = self.archive_limit(id);
            while let Some(entries) = self.topic_history.get(&id)
                && entries.len() > keep
            {
                self.remove_history(entries[0]);
            }
        }
    }

    pub(crate) fn terminal_since(&self, id: NodeId, after: u64) -> TerminalBatch {
        // Even when archiving is disabled the current payload is still readable.
        let limit = self.visible_limit(id).max(1);
        let mut entries: Vec<_> = self
            .recent_messages(id)
            .take(limit)
            .take_while(|message| message.sequence > after)
            .map(|message| TerminalEntry {
                sequence: message.sequence,
                payload: message.payload.clone(),
                preview: if message.payload.is_none() {
                    message.preview.clone()
                } else {
                    None
                },
            })
            .collect();
        entries.reverse();
        TerminalBatch { limit, entries }
    }

    fn history_limit(&self, topic: &str) -> usize {
        if self.subscriptions.is_empty() {
            return HISTORY_ENTRIES + 1;
        }
        self.subscriptions
            .iter()
            .filter(|subscription| subscription.matches(topic))
            .map(|subscription| subscription.history_limit.unwrap_or(HISTORY_ENTRIES + 1))
            .max()
            .unwrap_or_default()
    }

    pub(crate) fn ingest(&mut self, topic: &str, payload: Bytes, qos: QoS, retained: bool) {
        self.received += 1;
        self.sequence += 1;
        let Some(mut id) = self.topic_node(topic) else {
            // Reserve a sequence slot without tracking or retaining the rejected topic.
            self.traffic.record(
                0,
                self.sequence,
                crate::traffic::now_ms(),
                payload.len(),
                qos,
                retained,
            );
            self.untracked_messages += 1;
            return;
        };
        let row_id = id;
        if self.nodes[id as usize].cleared {
            // Live echoes of our empty retained PUBLISH can arrive without RETAIN.
            // Count them as traffic but keep the tree clear, including duplicate echoes.
            if payload.is_empty() {
                self.traffic.record(
                    id,
                    self.sequence,
                    crate::traffic::now_ms(),
                    0,
                    qos,
                    retained,
                );
                return;
            }
            self.set_visible(id, true);
        }
        if self.nodes[id as usize].own_messages == 0 {
            self.nodes[id as usize].history_limit = self.history_limit(topic);
        }
        if let Some(old) = self.nodes[id as usize].message.take() {
            if let Some(bytes) = &old.payload {
                self.payload_order.remove(id);
                self.payload_bytes -= bytes.len();
            }
            let limit = self.archive_limit(id);
            if limit != 0 {
                self.archive(id, old, limit);
            }
        }

        let payload_size = payload.len();
        let payload = if payload_size <= self.payload_budget {
            while self.payload_bytes > self.payload_budget - payload_size {
                let oldest = self
                    .payload_order
                    .pop_oldest()
                    .expect("buffered bytes have an owner");
                let message = self.nodes[oldest as usize]
                    .message
                    .as_mut()
                    .expect("buffered message exists");
                let bytes = message.payload.take().expect("buffered message has bytes");
                message.preview = Some(row_preview(&bytes));
                self.payload_bytes -= bytes.len();
                message.revision = self.sequence;
            }
            self.payload_bytes += payload_size;
            self.payload_order.append(id);
            Some(payload)
        } else {
            None
        };
        let received_at_ms = crate::traffic::now_ms();
        self.traffic.record(
            row_id,
            self.sequence,
            received_at_ms,
            payload_size,
            qos,
            retained,
        );
        let row = &mut self.nodes[row_id as usize];
        if row.own_messages == 0 {
            row.first_ms = received_at_ms;
        }
        row.own_messages += 1;
        row.message = Some(Message {
            revision: self.sequence,
            sequence: self.sequence,
            topic_sequence: row.own_messages,
            received_at_ms,
            payload_size,
            qos,
            retained,
            payload,
            preview: None,
        });
        while id != 0 {
            let node = &mut self.nodes[id as usize];
            node.messages += 1;
            node.activity_ms = received_at_ms;
            id = node.parent;
        }
    }

    fn archive(&mut self, id: NodeId, mut message: Message, limit: usize) {
        if let Some(entries) = self.topic_history.get_mut(&id)
            && entries.len() >= limit
        {
            let oldest = entries[0];
            self.remove_history(oldest);
        }
        if message.preview.is_none() {
            message.preview = message.payload.as_deref().map(row_preview);
        }
        if message.payload_size > self.history_byte_budget {
            message.payload = None;
        }
        let size = message.payload.as_ref().map_or(0, Bytes::len);
        while self.history_bytes + size > self.history_byte_budget {
            let oldest = *self
                .history_payloads
                .first()
                .expect("history payload budget has an owner");
            self.history_payloads.remove(&oldest);
            let archived = &mut self.history.get_mut(&oldest).expect("history exists").1;
            let bytes = archived.payload.take().expect("history payload exists");
            self.history_bytes -= bytes.len();
        }
        while self.history.len() >= HISTORY_ENTRIES {
            let (&oldest, _) = self
                .history
                .first_key_value()
                .expect("history has an owner");
            self.remove_history(oldest);
        }
        self.history_bytes += size;
        let sequence = message.sequence;
        if message.payload.is_some() {
            self.history_payloads.insert(sequence);
        }
        self.topic_history
            .entry(id)
            .or_default()
            .push_back(sequence);
        self.history.insert(sequence, (id, message));
    }

    fn remove_history(&mut self, sequence: u64) {
        let (id, message) = self
            .history
            .remove(&sequence)
            .expect("archived message exists");
        self.history_payloads.remove(&sequence);
        self.history_bytes -= message.payload.as_ref().map_or(0, Bytes::len);
        let entries = self
            .topic_history
            .get_mut(&id)
            .expect("topic history exists");
        let removed = entries.pop_front();
        debug_assert_eq!(removed, Some(sequence));
        if entries.is_empty() {
            self.topic_history.remove(&id);
        }
    }

    pub(crate) fn clear(&mut self) -> Self {
        let empty = Self {
            sequence: self.sequence,
            subscriptions: std::mem::take(&mut self.subscriptions),
            traffic: self.traffic.empty(),
            ..Self::default()
        };
        std::mem::replace(self, empty)
    }

    pub(crate) fn traffic_read(&self, query: &crate::TrafficQuery) -> crate::traffic::TrafficRead {
        let mut paths = Vec::with_capacity(self.topics.len());
        for (id, node) in self.nodes.iter().enumerate() {
            if !node.cleared
                && let Some(path) = &node.topic
            {
                paths.push((id as NodeId, path.clone(), node.first_ms));
            }
        }
        self.traffic.read(query, paths)
    }

    pub(crate) fn traffic_topic_chain(&self, path: &str) -> Option<Vec<NodeId>> {
        let mut chain = Vec::new();
        let mut id = 0;
        for level in path.split('/') {
            id = *self.nodes[id as usize].children.get(level)?;
            chain.push(id);
        }
        (self.nodes[id as usize].topics > 0).then_some(chain)
    }

    fn topic_node(&mut self, topic: &str) -> Option<NodeId> {
        if let Some(id) = self.topics.get(topic) {
            return Some(*id);
        }

        let mut parent = 0;
        let mut levels = topic.split('/').peekable();
        while let Some(level) = levels.peek() {
            let Some(&next) = self.nodes[parent as usize].children.get(*level) else {
                break;
            };
            parent = next;
            levels.next();
        }
        let additional_nodes = levels.clone().count();
        let additional_bytes = topic.len() + 2 * levels.clone().map(str::len).sum::<usize>();
        if self.nodes.len() + additional_nodes > MAX_TREE_NODES
            || self.name_bytes + additional_bytes > MAX_TOPIC_NAME_BYTES
        {
            return None;
        }
        for level in levels {
            let child = self.nodes.len() as NodeId;
            self.nodes.push(Node {
                parent,
                label: Arc::from(level),
                ..Node::default()
            });
            self.nodes[parent as usize]
                .children
                .insert(level.to_owned(), child);
            parent = child;
        }
        let name: Arc<str> = Arc::from(topic);
        self.nodes[parent as usize].topic = Some(name.clone());
        self.topics.insert(name, parent);
        self.name_bytes += additional_bytes;
        self.set_visible(parent, true);
        Some(parent)
    }

    pub(crate) fn is_current_retained(&self, id: NodeId, sequence: u64, topic: &str) -> bool {
        self.nodes.get(id as usize).is_some_and(|node| {
            node.topic.as_deref() == Some(topic)
                && node
                    .current()
                    .is_some_and(|m| m.sequence == sequence && m.retained && m.payload_size > 0)
        })
    }

    pub(crate) fn is_cleared(&self, topic: &str) -> bool {
        self.topics
            .get(topic)
            .is_some_and(|id| self.nodes[*id as usize].cleared)
    }

    pub(crate) fn hide_cleared_topic(&mut self, topic: &str) {
        if let Some(&id) = self.topics.get(topic)
            && !self.nodes[id as usize].cleared
        {
            self.set_visible(id, false);
        }
    }

    // Keep IDs and history stable. A cleared node may still route to visible descendants.
    fn set_visible(&mut self, mut id: NodeId, visible: bool) {
        self.topology += 1;
        let topic = &mut self.nodes[id as usize];
        topic.cleared = !visible;
        let messages = topic.own_messages;
        loop {
            let node = &mut self.nodes[id as usize];
            if visible {
                node.topics += 1;
            } else {
                node.topics -= 1;
            }
            if id == 0 {
                break;
            }
            if visible {
                node.messages += messages;
            } else {
                node.messages -= messages;
            }
            id = node.parent;
        }
    }

    pub(crate) fn snapshot(
        &self,
        revision: u64,
        connection: ConnectionState,
        notice: Option<String>,
        request: &OutlineRequest,
        options: BrowserOptions,
    ) -> MonitorSnapshot {
        let matches =
            TopicQuery::new(&request.query, options).map(|query| self.matching_nodes(&query));
        let ignore_expansion = matches.is_some();
        let expanded = if ignore_expansion {
            &[][..]
        } else {
            request.expanded.as_slice()
        };
        let limit = request.limit.clamp(1, MAX_OUTLINE_ROWS) as usize;
        let mut visible = self
            .outline(expanded, options.expand_all || ignore_expansion, |id| {
                matches.as_ref().is_none_or(|matches| matches.contains(&id))
            })
            .skip(request.offset as usize);
        let rows = visible
            .by_ref()
            .take(limit)
            .map(|entry| {
                let node = &self.nodes[entry.id as usize];
                self.project_row(entry, (node.topics, node.messages), row_preview)
            })
            .collect();
        self.view_snapshot(revision, connection, notice, rows, visible.next().is_some())
    }

    fn outline(
        &self,
        expanded: &[NodeId],
        expand_all: bool,
        includes: impl Fn(NodeId) -> bool,
    ) -> impl Iterator<Item = TopicOutlineRow> {
        let expanded: HashSet<_> = expanded.iter().copied().collect();
        let mut children = vec![self.nodes[0].children.values()];
        std::iter::from_fn(move || {
            loop {
                let level = children.last_mut()?;
                let Some(&id) = level.next() else {
                    children.pop();
                    continue;
                };
                if !includes(id) {
                    continue;
                }
                let node = &self.nodes[id as usize];
                let depth = children.len() as u32 - 1;
                if node.topics == 0 {
                    continue;
                }
                let has_children = node.topics > u32::from(node.current().is_some());
                let expanded = has_children && (expanded.contains(&id) != expand_all);
                if expanded {
                    children.push(node.children.values());
                }
                return Some(TopicOutlineRow {
                    id,
                    depth,
                    label: node.label.clone(),
                    expanded,
                    has_children,
                });
            }
        })
    }

    fn project_row(
        &self,
        entry: TopicOutlineRow,
        counts: (u32, u64),
        preview: impl FnOnce(&[u8]) -> String,
    ) -> TopicRow {
        let node = &self.nodes[entry.id as usize];
        TopicRow {
            id: entry.id,
            depth: entry.depth,
            label: entry.label.to_string(),
            expanded: entry.expanded,
            has_children: entry.has_children,
            has_message: node.current().is_some(),
            messages: counts.1,
            topics: counts.0,
            preview: node
                .current()
                .and_then(|message| message.payload.as_deref())
                .map(preview),
        }
    }

    fn view_snapshot(
        &self,
        revision: u64,
        connection: ConnectionState,
        notice: Option<String>,
        rows: Vec<TopicRow>,
        has_more: bool,
    ) -> MonitorSnapshot {
        MonitorSnapshot {
            revision,
            connection,
            notice,
            received: self.received,
            topics: self.nodes[0].topics,
            untracked_messages: self.untracked_messages,
            buffered_bytes: self.payload_bytes as u64,
            rows,
            has_more,
        }
    }

    pub(crate) fn topic_path(&self, id: u32) -> Option<String> {
        if id == 0 {
            return None;
        }
        let node = self.nodes.get(id as usize)?;
        if let Some(topic) = &node.topic {
            return Some(topic.to_string());
        }
        let mut parts = Vec::new();
        let mut ancestor = id;
        while ancestor != 0 {
            let node = &self.nodes[ancestor as usize];
            parts.push(node.label.as_ref());
            ancestor = node.parent;
        }
        parts.reverse();
        Some(parts.join("/"))
    }

    fn matching_nodes(&self, query: &TopicQuery) -> HashSet<NodeId> {
        let mut matches = HashSet::new();
        for (topic, id) in &self.topics {
            if self.nodes[*id as usize].cleared {
                continue;
            }
            let preview = if query.includes_preview() {
                self.nodes[*id as usize]
                    .message
                    .as_ref()
                    .and_then(|message| message.payload.as_deref())
                    .map(row_preview)
            } else {
                None
            };
            if query.matches(topic, preview.as_deref()) {
                let mut id = *id;
                while id != 0 && matches.insert(id) {
                    id = self.nodes[id as usize].parent;
                }
            }
        }
        matches
    }

    pub(crate) fn detail(&self, id: u32, since_revision: Option<u64>) -> Option<SelectedMessage> {
        let node = self.nodes.get(id as usize)?;
        let message = node.current()?;
        if since_revision == Some(message.revision) {
            return None;
        }
        Some(SelectedMessage {
            topic: node.topic.clone()?,
            message: message.clone(),
        })
    }

    pub(crate) fn payload(&self, id: u32, sequence: u64) -> Option<Bytes> {
        self.message_at(id, sequence)?.payload.clone()
    }

    fn message_at(&self, id: u32, sequence: u64) -> Option<&Message> {
        let latest = self.nodes.get(id as usize)?.message.as_ref()?;
        if latest.sequence == sequence {
            return Some(latest);
        }
        self.archived_messages(id)
            .find(|message| message.sequence == sequence)
    }

    pub(crate) fn detail_at(&self, id: u32, sequence: u64) -> Option<SelectedMessage> {
        Some(SelectedMessage {
            topic: self.nodes.get(id as usize)?.topic.clone()?,
            message: self.message_at(id, sequence)?.clone(),
        })
    }

    pub(crate) fn history(&self, id: u32, revision: u64) -> TopicHistory {
        let entries = self
            .recent_messages(id)
            .take(self.visible_limit(id))
            .map(HistoryEntry::from)
            .collect();
        TopicHistory { revision, entries }
    }

    pub(crate) fn history_preview(&self, id: u32, revision: u64) -> HistoryPreview {
        let visible_limit = self.visible_limit(id);
        let entries = self
            .recent_messages(id)
            .take(visible_limit)
            .map(|message| HistoryPreviewEntry {
                message: HistoryEntry::from(message),
                preview: message
                    .preview
                    .clone()
                    .or_else(|| message.payload.as_deref().map(row_preview)),
                payload_available: message.payload.is_some(),
            })
            .collect();
        HistoryPreview {
            revision,
            visible_limit,
            entries,
        }
    }

    pub(crate) fn topic_message_stats(&self, id: u32, samples: usize) -> Option<TopicMessageStats> {
        let node = self.nodes.get(id as usize)?;
        let mut recent = self.recent_messages(id).take(samples.clamp(2, 50));
        let latest = recent.next()?.received_at_ms;
        let mut oldest = latest;
        let mut intervals = 0;
        for message in recent {
            oldest = message.received_at_ms;
            intervals += 1;
        }
        Some(TopicMessageStats {
            count: node.own_messages,
            average_interval_ms: latest.saturating_sub(oldest).checked_div(intervals),
        })
    }

    fn recent_messages(&self, id: u32) -> impl Iterator<Item = &Message> {
        let latest = self
            .nodes
            .get(id as usize)
            .and_then(|node| node.message.as_ref());
        latest.into_iter().chain(self.archived_messages(id))
    }

    fn archived_messages(&self, id: u32) -> impl Iterator<Item = &Message> {
        self.topic_history
            .get(&id)
            .into_iter()
            .flatten()
            .rev()
            .map(|archive| &self.history[archive].1)
    }

    pub(crate) fn chart_samples(&self, topic: &str, after: u64) -> Vec<MessageSample> {
        let Some(id) = self.topics.get(topic) else {
            return Vec::new();
        };
        if self.nodes[*id as usize].cleared {
            return Vec::new();
        }
        let mut samples: Vec<_> = self
            .recent_messages(*id)
            .take_while(|message| message.sequence > after)
            .take(CHART_SAMPLE_LIMIT)
            .map(|message| MessageSample {
                sequence: message.sequence,
                received_at_ms: message.received_at_ms,
                payload: message
                    .payload
                    .as_ref()
                    .filter(|bytes| bytes.len() <= CHART_PAYLOAD_LIMIT)
                    .cloned(),
            })
            .collect();
        samples.reverse();
        samples
    }
}

impl From<&Message> for HistoryEntry {
    fn from(message: &Message) -> Self {
        Self {
            sequence: message.sequence,
            topic_sequence: message.topic_sequence,
            received_at_ms: message.received_at_ms,
            payload_size: message.payload_size as u64,
            qos: message.qos,
            retained: message.retained,
        }
    }
}

pub(crate) struct MessageSample {
    sequence: u64,
    received_at_ms: u64,
    payload: Option<Bytes>,
}

impl From<MessageSample> for ChartSample {
    fn from(sample: MessageSample) -> Self {
        Self {
            sequence: sample.sequence,
            received_at_ms: sample.received_at_ms,
            payload: sample.payload.map(|bytes| bytes.to_vec()),
        }
    }
}

impl SelectedMessage {
    pub(crate) fn into_detail(self) -> MessageDetail {
        let Self { topic, message } = self;
        let (preview, binary, truncated) = message.payload.as_ref().map_or_else(
            || (message.preview.clone(), false, message.preview.is_some()),
            |bytes| {
                let sample = &bytes[..bytes.len().min(DETAIL_PREVIEW_BYTES)];
                let (text, binary) = payload_preview(sample, sample.len() < bytes.len());
                (Some(text.into_owned()), binary, sample.len() < bytes.len())
            },
        );
        MessageDetail {
            revision: message.revision,
            sequence: message.sequence,
            topic_sequence: message.topic_sequence,
            topic: topic.to_string(),
            received_at_ms: message.received_at_ms,
            payload_size: message.payload_size as u64,
            qos: message.qos,
            retained: message.retained,
            preview,
            payload_available: message.payload.is_some(),
            binary,
            truncated,
        }
    }
}

// Keep the raw payload intact for Message and Terminal, but hide SGR codes in summaries.
fn without_sgr(text: Cow<'_, str>) -> Cow<'_, str> {
    if !text.contains('\x1b') {
        return text;
    }
    let mut plain = String::with_capacity(text.len());
    let mut rest = text.as_ref();
    while let Some((before, after)) = rest.split_once("\x1b[") {
        plain.push_str(before);
        let suffix = after.trim_start_matches(|c: char| c.is_ascii_digit() || c == ';' || c == ':');
        if let Some(tail) = suffix.strip_prefix('m') {
            rest = tail;
        } else {
            plain.push_str("\x1b[");
            rest = after;
        }
    }
    plain.push_str(rest);
    Cow::Owned(plain)
}

fn row_preview(bytes: &[u8]) -> String {
    let sample = &bytes[..bytes.len().min(ROW_PREVIEW_BYTES)];
    let (text, _) = payload_preview(sample, sample.len() < bytes.len());
    let mut text = without_sgr(text).replace(['\n', '\r', '\t'], " ");
    if sample.len() < bytes.len() {
        text.push('…');
    }
    text
}

fn payload_preview(bytes: &[u8], clipped: bool) -> (Cow<'_, str>, bool) {
    match std::str::from_utf8(bytes) {
        Ok(text) if !text.contains('\0') => (Cow::Borrowed(text), false),
        Err(error) if clipped && error.error_len().is_none() && !bytes.contains(&0) => (
            String::from_utf8_lossy(&bytes[..error.valid_up_to()]),
            false,
        ),
        _ => {
            use std::fmt::Write;
            let mut hex = String::new();
            for (index, byte) in bytes.iter().enumerate() {
                if index > 0 {
                    hex.push(if index % 16 == 0 { '\n' } else { ' ' });
                }
                write!(hex, "{byte:02X}").expect("writing to String cannot fail");
            }
            (Cow::Owned(hex), true)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_topic_extends_only_its_own_history_and_trims_on_switch() {
        let mut store = TopicStore::with_subscriptions(vec![Subscription {
            filter: "#".into(),
            qos: QoS::AtMostOnce,
            history_limit: Some(2),
        }]);
        let send = |store: &mut TopicStore, topic: &str, n: usize| {
            store.ingest(
                topic,
                Bytes::from(format!("\x1b[32m{n}\x1b[0m")),
                QoS::AtMostOnce,
                false,
            );
        };
        for n in 0..3 {
            send(&mut store, "log", n);
        }
        let log = store.topics["log"];
        store.set_open_topic(Some(log), 5);
        let first = store.terminal_since(log, 0);
        assert_eq!(first.entries.len(), 2);
        let cursor = first.entries.last().unwrap().sequence;
        for n in 3..7 {
            send(&mut store, "log", n);
            send(&mut store, "other", n);
        }
        let extra = store.terminal_since(log, cursor);
        assert_eq!(extra.entries.len(), 4);
        assert_eq!(
            extra.entries[0].payload.as_deref(),
            Some(&b"\x1b[32m3\x1b[0m"[..])
        );
        assert_eq!(store.history_preview(log, 1).entries.len(), 5);
        let other = store.topics["other"];
        assert_eq!(store.history(other, 1).entries.len(), 2);
        store.set_open_topic(Some(log), 3);
        assert_eq!(store.terminal_since(log, 0).entries.len(), 3);
        store.set_open_topic(Some(other), 5);
        assert_eq!(store.terminal_since(log, 0).entries.len(), 2);
        assert_eq!(store.topic_history[&log].len(), 1);
        assert_eq!(store.history_bytes, 2 * b"\x1b[32m6\x1b[0m".len());
        store.clear();
        assert!(store.open_topic.is_none());
    }

    #[test]
    fn disabled_history_resumes_after_closing_topic_and_keeps_raw_payload() {
        let mut store = TopicStore::with_subscriptions(vec![Subscription {
            filter: "#".into(),
            qos: QoS::AtMostOnce,
            history_limit: Some(0),
        }]);
        let raw = Bytes::from_static(b"\x1b[1;33m[W] WiFi\x1b[0m");
        store.ingest("logs", raw.clone(), QoS::AtMostOnce, false);
        let id = store.topics["logs"];
        store.set_open_topic(Some(id), 5000);
        store.ingest("logs", Bytes::from_static(b"next"), QoS::AtMostOnce, false);
        let preview = store.history_preview(id, 1);
        assert_eq!(preview.entries[1].preview.as_deref(), Some("[W] WiFi"));
        assert_eq!(store.terminal_since(id, 0).entries[0].payload, Some(raw));
        store.set_open_topic(None, 0);
        assert!(store.history(id, 2).entries.is_empty());
        assert_eq!(store.terminal_since(id, 0).entries.len(), 1);
        assert_eq!(store.history_bytes, 0);
    }

    #[test]
    fn matching_rows_preserve_ancestors_and_branch_counts() {
        let mut store = TopicStore::default();
        for topic in [
            "plant/line1/temperature",
            "plant/line1",
            "plant/line2/pressure",
            "plant/line1",
        ] {
            store.ingest(topic, Bytes::from_static(b"123"), QoS::AtLeastOnce, false);
        }
        let view = store.snapshot(
            10,
            ConnectionState::Connected,
            None,
            &OutlineRequest {
                query: "temperature".into(),
                expanded: vec![],
                offset: 0,
                limit: 2,
                since_revision: None,
            },
            BrowserOptions::default(),
        );
        assert_eq!(
            view.rows
                .iter()
                .map(|row| row.label.as_str())
                .collect::<Vec<_>>(),
            ["plant", "line1"]
        );
        assert_eq!(view.rows[0].messages, 4);
        assert_eq!(view.rows[0].topics, 3);
        assert!(view.rows[1].has_message);
        assert!(view.has_more);
    }

    #[test]
    fn payload_budget_evicts_old_bytes_without_removing_topics() {
        let mut store = TopicStore {
            payload_budget: 4,
            ..TopicStore::default()
        };
        store.ingest("first", Bytes::from_static(b"four"), QoS::AtMostOnce, false);
        store.ingest(
            "second",
            Bytes::from_static(b"three"),
            QoS::AtMostOnce,
            false,
        );
        store.ingest("second", Bytes::from_static(b"two"), QoS::AtMostOnce, false);
        store.ingest("third", Bytes::from_static(b"x"), QoS::AtMostOnce, false);
        assert_eq!(store.payload_bytes, 4);
        assert_eq!(store.topics.len(), 3);
        let first = store
            .detail(store.topics["first"], None)
            .unwrap()
            .into_detail();
        assert_eq!(first.payload_size, 4);
        assert_eq!(first.preview.as_deref(), Some("four"));
        assert!(!first.payload_available);
        assert_eq!(
            store.payload(store.topics["second"], 3).unwrap(),
            Bytes::from_static(b"two")
        );
        assert!(store.payload(store.topics["second"], 2).is_none());
    }

    #[test]
    fn subscription_history_limits_keep_latest_and_prefer_the_highest_matching_limit() {
        let subscription = |filter: &str, limit| Subscription {
            filter: filter.into(),
            qos: QoS::AtLeastOnce,
            history_limit: Some(limit),
        };
        let mut store = TopicStore::with_subscriptions(vec![
            subscription("lab/#", 0),
            subscription("lab/+/reading", 2),
            subscription("$share/group/lab/meter/#", 3),
            subscription("$SYS/info", 1),
        ]);
        let send = |store: &mut TopicStore| {
            for _ in 0..5 {
                for topic in [
                    "lab/state",
                    "lab/sensor/reading",
                    "lab/meter/reading",
                    "$SYS/info",
                ] {
                    store.ingest(topic, Bytes::from_static(b"42"), QoS::AtLeastOnce, false);
                }
            }
        };
        let verify = |store: &TopicStore| {
            for (topic, limit) in [
                ("lab/state", 0),
                ("lab/sensor/reading", 2),
                ("lab/meter/reading", 3),
                ("$SYS/info", 1),
            ] {
                let id = store.topics[topic];
                let history = store.history_preview(id, 1);
                assert_eq!(history.entries.len(), limit, "{topic}");
                assert_eq!(store.recent_messages(id).count(), limit.max(1));
            }
            assert_eq!(store.history.len(), 3);
        };
        send(&mut store);
        verify(&store);
        store.clear();
        send(&mut store);
        verify(&store);
    }

    #[test]
    fn busy_unrelated_topics_do_not_evict_a_sparse_topics_recent_history() {
        let mut store = TopicStore::with_subscriptions(vec![Subscription {
            filter: "z/#".into(),
            qos: QoS::AtLeastOnce,
            history_limit: Some(10),
        }]);
        let send = |store: &mut TopicStore, topic: &str| {
            store.ingest(topic, Bytes::from_static(b"x"), QoS::AtLeastOnce, false);
        };
        send(&mut store, "z/target");
        for device in 0..300 {
            let topic = format!("z/device-{device}");
            for _ in 0..11 {
                send(&mut store, &topic);
            }
        }
        send(&mut store, "z/target");
        let history = store.history_preview(store.topics["z/target"], 1);
        assert_eq!(history.entries.len(), 2);
        assert_eq!(history.entries[0].message.topic_sequence, 2);
        assert_eq!(history.entries[1].message.topic_sequence, 1);
        assert!(history.entries[0].message.sequence > 3_000);
    }

    #[test]
    fn history_exposes_the_full_configured_limit_after_a_command_burst() {
        let limit = Subscription::MAX_HISTORY;
        let mut store = TopicStore::with_subscriptions(vec![Subscription {
            filter: "demo/+/commands".into(),
            qos: QoS::AtLeastOnce,
            history_limit: Some(limit),
        }]);
        let topic = "demo/device/commands";
        for index in 1..=limit + 1 {
            let payload = if index == 2 {
                Bytes::from_static(br#"{"command":"setSchedule"}"#)
            } else {
                Bytes::from_static(br#"{"command":"status"}"#)
            };
            store.ingest(topic, payload, QoS::AtLeastOnce, false);
        }

        let id = store.topics[topic];
        let preview = store.history_preview(id, 1);
        assert_eq!(preview.visible_limit, limit);
        assert_eq!(preview.entries.len(), limit);
        assert_eq!(store.history(id, 1).entries.len(), limit);
        let command = preview.entries.last().unwrap();
        assert_eq!(command.message.topic_sequence, 2);
        assert_eq!(
            command.preview.as_deref(),
            Some(r#"{"command":"setSchedule"}"#)
        );
    }

    #[test]
    fn payload_pressure_preserves_history_rows_and_previews() {
        let mut store = TopicStore {
            history_byte_budget: 4,
            ..TopicStore::default()
        };
        let send = |store: &mut TopicStore, topic: &str, value: &'static [u8]| {
            store.ingest(topic, Bytes::from_static(value), QoS::AtLeastOnce, false);
        };
        send(&mut store, "target", b"one");
        send(&mut store, "target", b"two");
        send(&mut store, "noise", b"aaa");
        send(&mut store, "noise", b"bbb");
        let id = store.topics["target"];
        let history = store.history_preview(id, 1);
        assert_eq!(history.entries.len(), 2);
        assert_eq!(history.entries[1].preview.as_deref(), Some("one"));
        assert!(!history.entries[1].payload_available);
        assert_eq!(store.history_bytes, 3);
        let detail = store
            .detail_at(id, history.entries[1].message.sequence)
            .unwrap()
            .into_detail();
        assert_eq!(detail.preview.as_deref(), Some("one"));
        assert!(detail.truncated);
    }

    #[test]
    fn replacing_resident_payloads_preserves_eviction_order_and_history() {
        let mut store = TopicStore {
            payload_budget: 6,
            ..TopicStore::default()
        };
        let mut publish = |topic, bytes| {
            store.ingest(topic, Bytes::from_static(bytes), QoS::AtLeastOnce, false);
        };
        publish("a", b"AA");
        publish("b", b"BB");
        publish("c", b"CC");
        publish("b", b"bb");
        publish("a", b"aa");
        publish("d", b"DDDD");
        assert_eq!(store.payload_bytes, 6);
        assert_eq!(
            store.payload(store.topics["a"], 5).as_deref(),
            Some(&b"aa"[..])
        );
        assert!(store.payload(store.topics["b"], 4).is_none());
        assert!(store.payload(store.topics["c"], 3).is_none());
        assert_eq!(
            store.payload(store.topics["d"], 6).as_deref(),
            Some(&b"DDDD"[..])
        );
        assert_eq!(
            store.payload(store.topics["b"], 2).as_deref(),
            Some(&b"BB"[..])
        );
    }
}

// Run with cargo test --release --lib traffic_ingest_probe -- --ignored --nocapture
#[cfg(test)]
#[test]
#[ignore = "release-mode performance probe"]
fn traffic_ingest_probe() {
    use std::time::Instant;
    for (topic_count, size, count) in [
        (2_000, 256, 500_000),
        (20_000, 256, 500_000),
        (2_000, 32768, 100_000),
    ] {
        let topics: Vec<_> = (0..topic_count)
            .map(|id| format!("site/{}/device/{id}/value", id % 100))
            .collect();
        let payload = Bytes::from(vec![b'x'; size]);
        let mut runs = Vec::new();
        for _ in 0..5 {
            let mut store = TopicStore::default();
            let start = Instant::now();
            for index in 0..count {
                store.ingest(
                    &topics[index % topic_count],
                    payload.clone(),
                    QoS::AtMostOnce,
                    false,
                );
            }
            runs.push((count as f64 / start.elapsed().as_secs_f64()) as usize);
            assert_eq!(store.received, count as u64);
            assert_eq!(store.untracked_messages, 0);
        }
        runs.sort();
        println!(
            "topics={topic_count} bytes={size} median={}/s runs={runs:?}",
            runs[2]
        );
    }
}

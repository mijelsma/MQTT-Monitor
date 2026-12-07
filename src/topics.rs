mod browser;
mod payload_order;

pub use browser::{LiveTopicRow, TopicBrowser, TopicOutlineRow, TopicWindow};

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use std::time::{SystemTime, UNIX_EPOCH};

use bytes::Bytes;
use payload_order::PayloadOrder;

use crate::topic_query::TopicQuery;
use crate::{BrowserOptions, ConnectionState, QoS};

const MAX_TREE_NODES: usize = 100_000;
const MAX_TOPIC_NAME_BYTES: usize = 16 * 1024 * 1024;
const PAYLOAD_BUDGET: usize = 64 * 1024 * 1024;
const ROW_PREVIEW_BYTES: usize = 96;
const DETAIL_PREVIEW_BYTES: usize = 8 * 1024;
const MAX_OUTLINE_ROWS: u32 = 1_000;
const HISTORY_BYTES: usize = 8 * 1024 * 1024;
const HISTORY_ENTRIES: usize = 2_048;
const VISIBLE_HISTORY_ENTRIES: usize = 100;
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
    pub topic: String,
    pub received_at_ms: u64,
    pub payload_size: u64,
    pub qos: QoS,
    pub retained: bool,
    pub preview: Option<String>,
    pub binary: bool,
    pub truncated: bool,
}

#[cfg_attr(feature = "apple", derive(uniffi::Record))]
pub struct HistoryEntry {
    pub sequence: u64,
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
    pub entries: Vec<HistoryPreviewEntry>,
}

pub struct HistoryPreviewEntry {
    pub message: HistoryEntry,
    pub preview: Option<String>,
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
    received_at_ms: u64,
    payload_size: usize,
    qos: QoS,
    retained: bool,
    payload: Option<Bytes>,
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
    activity_ms: u64,
    topics: u32,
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
    history: VecDeque<(NodeId, Message)>,
    history_bytes: usize,
    sequence: u64,
    topology: u64,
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
            history: VecDeque::new(),
            history_bytes: 0,
            sequence: 0,
            topology: 0,
            received: 0,
            untracked_messages: 0,
        }
    }
}

impl TopicStore {
    pub(crate) fn ingest(&mut self, topic: &str, payload: Bytes, qos: QoS, retained: bool) {
        self.received += 1;
        self.sequence += 1;
        let Some(mut id) = self.topic_node(topic) else {
            self.untracked_messages += 1;
            return;
        };
        let row_id = id;
        if let Some(old) = self.nodes[id as usize].message.take() {
            if let Some(bytes) = &old.payload {
                self.payload_order.remove(id);
                self.payload_bytes -= bytes.len();
            }
            self.archive(id, old);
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
                self.payload_bytes -= message
                    .payload
                    .take()
                    .expect("buffered message has bytes")
                    .len();
                message.revision = self.sequence;
            }
            self.payload_bytes += payload_size;
            self.payload_order.append(id);
            Some(payload)
        } else {
            None
        };
        let received_at_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        let row = &mut self.nodes[row_id as usize];
        row.own_messages += 1;
        row.message = Some(Message {
            revision: self.sequence,
            sequence: self.sequence,
            received_at_ms,
            payload_size,
            qos,
            retained,
            payload,
        });
        while id != 0 {
            let node = &mut self.nodes[id as usize];
            node.messages += 1;
            node.activity_ms = received_at_ms;
            id = node.parent;
        }
    }

    fn archive(&mut self, id: NodeId, mut message: Message) {
        if message.payload_size > HISTORY_BYTES {
            message.payload = None;
        }
        let size = message.payload.as_ref().map_or(0, Bytes::len);
        while self.history_bytes + size > HISTORY_BYTES || self.history.len() >= HISTORY_ENTRIES {
            let (_, oldest) = self.history.pop_front().expect("history has an owner");
            self.history_bytes -= oldest.payload.as_ref().map_or(0, Bytes::len);
        }
        self.history_bytes += size;
        self.history.push_back((id, message));
    }

    pub(crate) fn clear(&mut self) -> Self {
        let empty = Self {
            sequence: self.sequence,
            ..Self::default()
        };
        std::mem::replace(self, empty)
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
        self.topology += 1;
        self.name_bytes += additional_bytes;
        let result = parent;
        while parent != 0 {
            let node = &mut self.nodes[parent as usize];
            node.topics += 1;
            parent = node.parent;
        }
        Some(result)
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
                let has_children = !node.children.is_empty();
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
            has_message: node.message.is_some(),
            messages: counts.1,
            topics: counts.0,
            preview: node
                .message
                .as_ref()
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
            topics: self.topics.len() as u32,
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
        let message = node.message.as_ref()?;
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
        self.history
            .iter()
            .rev()
            .find(|(node, message)| *node == id && message.sequence == sequence)
            .map(|(_, message)| message)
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
            .take(VISIBLE_HISTORY_ENTRIES)
            .map(HistoryEntry::from)
            .collect();
        TopicHistory { revision, entries }
    }

    pub(crate) fn history_preview(&self, id: u32, revision: u64) -> HistoryPreview {
        let entries = self
            .recent_messages(id)
            .take(VISIBLE_HISTORY_ENTRIES)
            .map(|message| HistoryPreviewEntry {
                message: HistoryEntry::from(message),
                preview: message.payload.as_deref().map(row_preview),
            })
            .collect();
        HistoryPreview { revision, entries }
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
        latest.into_iter().chain(
            self.history
                .iter()
                .rev()
                .filter_map(move |(node, message)| (*node == id).then_some(message)),
        )
    }

    pub(crate) fn chart_samples(&self, topic: &str, after: u64) -> Vec<MessageSample> {
        let Some(id) = self.topics.get(topic) else {
            return Vec::new();
        };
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
        let (preview, binary, truncated) =
            message
                .payload
                .as_ref()
                .map_or((None, false, false), |bytes| {
                    let sample = &bytes[..bytes.len().min(DETAIL_PREVIEW_BYTES)];
                    let (text, binary) = payload_preview(sample, sample.len() < bytes.len());
                    (Some(text.into_owned()), binary, sample.len() < bytes.len())
                });
        MessageDetail {
            revision: message.revision,
            sequence: message.sequence,
            topic: topic.to_string(),
            received_at_ms: message.received_at_ms,
            payload_size: message.payload_size as u64,
            qos: message.qos,
            retained: message.retained,
            preview,
            binary,
            truncated,
        }
    }
}

fn row_preview(bytes: &[u8]) -> String {
    let sample = &bytes[..bytes.len().min(ROW_PREVIEW_BYTES)];
    let (text, _) = payload_preview(sample, sample.len() < bytes.len());
    let mut text = text.replace(['\n', '\r', '\t'], " ");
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
        assert!(first.preview.is_none());
        assert_eq!(
            store.payload(store.topics["second"], 3).unwrap(),
            Bytes::from_static(b"two")
        );
        assert!(store.payload(store.topics["second"], 2).is_none());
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

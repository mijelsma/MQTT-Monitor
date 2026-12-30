use crate::i18n::tr;
use std::cell::RefCell;
use std::collections::{BTreeSet, VecDeque};
use std::ops::Range;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui_kit::SharedString;
use mqtt_monitor::{
    BrokerConnection, BrowserOptions, ConnectionState, HistoryPreview, LiveTopicRow, MessageDetail,
    MonitorSession, MonitorSnapshot, OutlineRequest, TopicBrowser, TopicMessageStats,
    TopicOutlineRow, TopicWindow,
};

use crate::preferences::{Scope, WordMatch};

pub(crate) const RATE_HISTORY_DURATION: Duration = Duration::from_secs(30);

pub struct Monitor {
    pub snapshot: Option<MonitorSnapshot>,
    pub matching_topics: Option<u32>,
    pub detail: Option<Inspection>,
    pub history: Option<HistoryPreview>,
    pub selected: Option<u32>,
    pub history_sequence: Option<u64>,
    pub historical: Option<Inspection>,
    pub query: String,
    pub scope: Scope,
    pub words: WordMatch,
    pub outline: Arc<[TopicOutlineRow]>,
    pub selected_path: Option<String>,
    live_rows: Vec<LiveTopicRow>,
    live_row_start: usize,
    presented_range: Option<Range<u32>>,
    browser: Arc<Mutex<TopicBrowser>>,
    pub rate: u64,
    pub(crate) rate_interval: Duration,
    rate_history: VecDeque<(Instant, u64)>,
    pub session: Option<Arc<MonitorSession>>,
    expansion: Expansion,
    pending_reveal: Option<u32>,
    filtered_expansion: Expansion,
    outline_epoch: u64,
    presented_epoch: Option<u64>,
    last_sample: Option<(Instant, u64)>,
}

#[derive(Default)]
struct Expansion {
    all: bool,
    exceptions: BTreeSet<u32>,
}

impl Expansion {
    fn new(all: bool) -> Self {
        Self {
            all,
            exceptions: BTreeSet::new(),
        }
    }

    fn toggle(&mut self, id: u32) {
        if !self.exceptions.insert(id) {
            self.exceptions.remove(&id);
        }
    }
}

pub struct ReadRequest {
    session: Arc<MonitorSession>,
    outline_epoch: u64,
    outline: OutlineRequest,
    browser: Arc<Mutex<TopicBrowser>>,
    range: Range<u32>,
    fetch_path: bool,
    options: BrowserOptions,
    topic: Option<u32>,
    since_detail: Option<u64>,
    history: bool,
    rate_samples: usize,
    since_history: Option<u64>,
    historical: Option<u64>,
}

pub struct ReadResult {
    session: Arc<MonitorSession>,
    outline_epoch: u64,
    topic: Option<u32>,
    historical_sequence: Option<u64>,
    outline: Option<TopicWindow>,
    range: Range<u32>,
    selected_path: Option<String>,
    detail: Option<Inspection>,
    history: Option<HistoryPreview>,
    historical: Option<Inspection>,
}

pub struct Inspection {
    pub message: MessageDetail,
    pub json: Option<JsonPreview>,
    pub bytes: Option<bytes::Bytes>,
    pub stats: Option<TopicMessageStats>,
    pub numeric_fields: Vec<crate::charts::NumericField>,
}

pub struct JsonPreview {
    minified: SharedString,
    pretty: RefCell<Option<(usize, SharedString)>>,
}

impl JsonPreview {
    fn new(text: &str) -> Self {
        Self {
            minified: crate::inspector_payload::format_json(text, None).into(),
            pretty: RefCell::default(),
        }
    }

    pub fn text(&self, minify: bool, limit: usize) -> SharedString {
        if minify {
            return self.minified.clone();
        }
        let mut cached = self.pretty.borrow_mut();
        if let Some((previous, text)) = &*cached
            && *previous == limit
        {
            return text.clone();
        }
        let text: SharedString =
            crate::inspector_payload::format_json(&self.minified, Some(limit)).into();
        *cached = Some((limit, text.clone()));
        text
    }
}

impl Inspection {
    fn new(session: &MonitorSession, id: u32, message: MessageDetail, rate_samples: usize) -> Self {
        let json = message
            .preview
            .as_ref()
            .filter(|_| !message.truncated && !message.binary)
            .and_then(|preview| serde_json::from_str::<serde_json::Value>(preview).ok());
        Self {
            json: message
                .preview
                .as_deref()
                .filter(|_| json.is_some())
                .map(JsonPreview::new),
            bytes: session.payload_prefix(id, message.sequence, usize::MAX),
            stats: session.topic_message_stats(id, rate_samples),
            numeric_fields: crate::charts::numeric_fields(json.as_ref()),
            message,
        }
    }
}

impl Monitor {
    pub fn new(scope: Scope, words: WordMatch) -> Self {
        Self {
            snapshot: None,
            matching_topics: None,
            detail: None,
            history: None,
            selected: None,
            history_sequence: None,
            historical: None,
            query: String::new(),
            scope,
            words,
            outline: Arc::from([]),
            selected_path: None,
            live_rows: Vec::new(),
            live_row_start: 0,
            presented_range: None,
            browser: Arc::new(Mutex::new(TopicBrowser::default())),
            rate: 0,
            rate_interval: Duration::from_secs(1),
            rate_history: VecDeque::new(),
            session: None,
            expansion: Expansion::default(),
            pending_reveal: None,
            filtered_expansion: Expansion::new(true),
            outline_epoch: 0,
            presented_epoch: None,
            last_sample: None,
        }
    }

    pub fn connection(&self) -> ConnectionState {
        self.session
            .as_ref()
            .map_or(ConnectionState::Disconnected, |session| {
                session.connection_state()
            })
    }

    pub fn active(&self) -> bool {
        matches!(
            self.connection(),
            ConnectionState::Connected
                | ConnectionState::Connecting
                | ConnectionState::Subscribing
                | ConnectionState::Retrying
        )
    }

    pub fn connect(&mut self, profile: BrokerConnection) -> anyhow::Result<()> {
        let session = MonitorSession::connect_with(profile)?;
        self.reset_session();
        self.session = Some(session);
        Ok(())
    }

    pub fn disconnect(&self) {
        if let Some(session) = &self.session {
            session.disconnect();
        }
    }

    pub fn reset_session(&mut self) {
        if let Some(session) = self.session.take() {
            session.disconnect();
        }
        let query = std::mem::take(&mut self.query);
        *self = Self::new(self.scope, self.words);
        self.query = query;
    }

    pub fn select(&mut self, id: Option<u32>) {
        if self.selected != id {
            self.selected = id;
            self.pending_reveal = None;
            self.selected_path = None;
            self.detail = None;
            self.history = None;
            self.select_history(None);
        }
    }

    pub fn select_history(&mut self, sequence: Option<u64>) {
        self.history_sequence = sequence;
        self.historical = None;
    }

    pub fn reveal(&mut self, id: u32, ancestors: &[u32]) {
        self.query.clear();
        for ancestor in ancestors {
            if self.expansion.all {
                self.expansion.exceptions.remove(ancestor);
            } else {
                self.expansion.exceptions.insert(*ancestor);
            }
        }
        self.select(Some(id));
        self.restart_outline();
        self.pending_reveal = Some(id);
    }

    pub fn take_reveal_index(&mut self) -> Option<usize> {
        if self.presented_epoch != Some(self.outline_epoch) {
            return None;
        }
        let id = self.pending_reveal.take()?;
        self.outline.iter().position(|row| row.id == id)
    }

    pub fn toggle_branch(&mut self, id: u32) {
        self.current_expansion_mut().toggle(id);
        self.outline_epoch += 1;
    }

    pub fn set_expanded(&mut self, expanded: bool) {
        *self.current_expansion_mut() = Expansion::new(expanded);
        self.outline_epoch += 1;
    }

    fn current_expansion_mut(&mut self) -> &mut Expansion {
        if self.query.trim().is_empty() {
            &mut self.expansion
        } else {
            &mut self.filtered_expansion
        }
    }

    pub fn clear(&mut self) {
        if let Some(session) = &self.session {
            session.clear_topics();
        }
        self.select(None);
        self.expansion = Expansion::default();
        self.restart_outline();
        self.outline = Arc::from([]);
        self.live_rows.clear();
        self.last_sample = None;
        self.rate = 0;
        self.rate_history.clear();
    }

    pub fn restart_outline(&mut self) {
        self.matching_topics = None;
        self.filtered_expansion = Expansion::new(true);
        self.outline_epoch += 1;
    }

    pub fn live_row(&self, index: usize) -> Option<&LiveTopicRow> {
        index
            .checked_sub(self.live_row_start)
            .and_then(|offset| self.live_rows.get(offset))
    }

    pub fn request(
        &self,
        history: bool,
        range: Range<u32>,
        rate_samples: usize,
    ) -> Option<ReadRequest> {
        let session = self.session.clone()?;
        let expansion = if self.query.trim().is_empty() {
            &self.expansion
        } else {
            &self.filtered_expansion
        };
        Some(ReadRequest {
            session,
            outline_epoch: self.outline_epoch,
            browser: self.browser.clone(),
            fetch_path: self.selected_path.is_none(),
            outline: OutlineRequest {
                query: self.query.clone(),
                expanded: expansion.exceptions.iter().copied().collect(),
                offset: range.start,
                limit: range.end - range.start,
                since_revision: self
                    .snapshot
                    .as_ref()
                    .filter(|_| {
                        self.presented_epoch == Some(self.outline_epoch)
                            && self.presented_range.as_ref() == Some(&range)
                    })
                    .map(|view| view.revision),
            },
            options: BrowserOptions {
                scope: self.scope.into(),
                match_mode: self.words.into(),
                expand_all: expansion.all,
            },
            range,
            topic: self.selected,
            since_detail: self.detail.as_ref().map(|detail| detail.message.revision),
            history,
            rate_samples,
            since_history: self.history.as_ref().map(|entries| entries.revision),
            historical: self.history_sequence.filter(|_| self.historical.is_none()),
        })
    }

    pub fn apply(&mut self, result: ReadResult) -> bool {
        let ReadResult {
            session,
            outline_epoch,
            topic,
            historical_sequence,
            outline,
            range,
            selected_path,
            detail,
            history,
            historical,
        } = result;
        if !self
            .session
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, &session))
        {
            return false;
        }
        let mut changed = false;
        if self.outline_epoch == outline_epoch
            && let Some(view) = outline
        {
            self.snapshot = Some(view.snapshot);
            self.matching_topics = view.matching_topics;
            self.outline = view.index;
            self.live_rows = view.rows;
            self.live_row_start = view.start;
            self.presented_range = Some(range);
            self.presented_epoch = Some(self.outline_epoch);
            changed = true;
        }
        if self.selected == topic {
            if let Some(path) = selected_path {
                self.selected_path = Some(path);
                changed = true;
            }
            if let Some(detail) = detail {
                self.detail = Some(detail);
                changed = true;
            }
            if let Some(history) = history {
                self.history = Some(history);
                changed = true;
            }
            if let Some(wanted) = historical_sequence
                && self.history_sequence == Some(wanted)
            {
                if historical.is_none() {
                    self.history_sequence = None;
                }
                self.historical = historical;
                changed = true;
            }
        }
        let received = self.snapshot.as_ref().map(|view| view.received);
        received.is_some_and(|received| self.update_rate(received, Instant::now())) || changed
    }

    pub(crate) fn rate_history(&self) -> impl Iterator<Item = (Instant, u64)> + '_ {
        self.rate_history.iter().copied()
    }

    fn update_rate(&mut self, received: u64, now: Instant) -> bool {
        let Some((last, count)) = self.last_sample else {
            self.last_sample = Some((now, received));
            return false;
        };
        let elapsed = now.duration_since(last);
        if elapsed < self.rate_interval {
            return false;
        }
        let rate = (received.saturating_sub(count) as f64 / elapsed.as_secs_f64()).round() as u64;
        let was_active = self.rate_history.iter().any(|&(_, sample)| sample != 0);
        while self
            .rate_history
            .front()
            .is_some_and(|&(time, _)| now.duration_since(time) > RATE_HISTORY_DURATION)
        {
            self.rate_history.pop_front();
        }
        self.rate_history.push_back((now, rate));
        self.rate = rate;
        self.last_sample = Some((now, received));
        was_active || rate != 0
    }
}

impl ReadRequest {
    pub fn fetch(self) -> ReadResult {
        let outline = self.session.browse_window(
            &mut self.browser.lock().expect("topic browser lock"),
            self.outline,
            self.options,
        );
        let selected_path = self
            .topic
            .filter(|_| self.fetch_path)
            .and_then(|id| self.session.topic_path(id));
        let detail = self.topic.and_then(|id| {
            self.session
                .detail(id, self.since_detail)
                .map(|message| Inspection::new(&self.session, id, message, self.rate_samples))
        });
        let history = self
            .topic
            .filter(|_| self.history)
            .and_then(|id| self.session.history_preview(id, self.since_history));
        let historical = self.topic.and_then(|id| {
            self.historical
                .and_then(|seq| self.session.detail_at(id, seq))
                .map(|message| Inspection::new(&self.session, id, message, self.rate_samples))
        });
        ReadResult {
            session: self.session,
            outline_epoch: self.outline_epoch,
            topic: self.topic,
            historical_sequence: self.historical,
            outline,
            range: self.range,
            selected_path,
            detail,
            history,
            historical,
        }
    }
}

pub fn state_name(state: ConnectionState) -> &'static str {
    match state {
        ConnectionState::Connected => tr("Connected"),
        ConnectionState::Connecting => tr("Connecting"),
        ConnectionState::Subscribing => tr("Subscribing"),
        ConnectionState::Retrying => tr("Reconnecting"),
        ConnectionState::Disconnected => tr("Disconnected"),
        ConnectionState::Failed => tr("Connection failed"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changing_the_array_limit_reflows_an_existing_preview() {
        let preview = JsonPreview::new("[ 1, 2 ]");
        let expanded = preview.text(false, 1);
        assert_eq!(&*expanded, "[\n  1,\n  2\n]");
        assert_eq!(&*preview.text(false, 2), "[1, 2]");
        assert_eq!(&*preview.text(true, 2), "[1,2]");
        assert_eq!(preview.text(false, 1), expanded);
    }

    #[test]
    #[ignore = "requires Mosquitto on 127.0.0.1:1884"]
    fn history_catches_up_after_no_ui_reads_while_messages_arrive() {
        use mqtt_monitor::{BrokerConnection, Protocol, QoS, Subscription};

        let prefix = format!("mqtt-monitor-background-history/{}", std::process::id());
        let topic = format!("{prefix}/value");
        let mut monitor = Monitor::new(Scope::Topic, WordMatch::Any);
        monitor
            .connect(BrokerConnection {
                host: "127.0.0.1".into(),
                port: 1884,
                protocol: Protocol::Mqtt5,
                client_id: None,
                random_client_id_suffix: true,
                username: None,
                password: None,
                tls: None,
                subscriptions: vec![Subscription {
                    filter: format!("{prefix}/#"),
                    qos: QoS::AtLeastOnce,
                    history_limit: Some(10),
                }],
            })
            .unwrap();
        let session = monitor.session.as_ref().unwrap().clone();
        let wait_until = |condition: &dyn Fn() -> bool| {
            let deadline = Instant::now() + Duration::from_secs(3);
            while !condition() {
                assert!(Instant::now() < deadline, "timed out waiting for broker");
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        wait_until(&|| session.connection_state() == ConnectionState::Connected);
        for index in 0..5 {
            session
                .publish(
                    topic.clone(),
                    format!("message-{index}").into_bytes(),
                    QoS::AtLeastOnce,
                    false,
                )
                .unwrap();
        }
        wait_until(&|| {
            session
                .snapshot(mqtt_monitor::OutlineRequest {
                    query: String::new(),
                    expanded: vec![],
                    offset: 0,
                    limit: 1,
                    since_revision: None,
                })
                .is_some_and(|snapshot| snapshot.received == 5)
        });

        monitor.set_expanded(true);
        let first = monitor.request(true, 0..100, 10).unwrap().fetch();
        assert!(monitor.apply(first));
        let id = monitor
            .outline
            .iter()
            .find(|row| row.label.as_ref() == "value")
            .unwrap()
            .id;
        monitor.select(Some(id));
        let selected = monitor.request(true, 0..100, 10).unwrap().fetch();
        assert!(monitor.apply(selected));
        assert_eq!(monitor.history.as_ref().unwrap().entries.len(), 5);

        for index in 5..7 {
            session
                .publish(
                    topic.clone(),
                    format!("message-{index}").into_bytes(),
                    QoS::AtLeastOnce,
                    false,
                )
                .unwrap();
        }
        wait_until(&|| {
            session
                .snapshot(mqtt_monitor::OutlineRequest {
                    query: String::new(),
                    expanded: vec![],
                    offset: 0,
                    limit: 1,
                    since_revision: None,
                })
                .is_some_and(|snapshot| snapshot.received == 7)
        });
        let refreshed = monitor.request(true, 0..100, 10).unwrap().fetch();
        assert!(monitor.apply(refreshed));
        assert_eq!(monitor.history.as_ref().unwrap().entries.len(), 7);
        monitor.disconnect();
    }

    #[test]
    fn rate_trend_records_equal_samples_and_expires_old_traffic() {
        let start = Instant::now();
        let mut monitor = Monitor::new(Scope::Topic, WordMatch::All);
        assert!(!monitor.update_rate(0, start));
        assert!(!monitor.update_rate(3, start + Duration::from_millis(500)));
        assert!(monitor.update_rate(6, start + Duration::from_secs(1)));
        assert!(monitor.update_rate(12, start + Duration::from_secs(2)));
        assert_eq!(
            monitor
                .rate_history()
                .map(|(_, rate)| rate)
                .collect::<Vec<_>>(),
            [6, 6]
        );

        assert!(monitor.update_rate(12, start + Duration::from_secs(33)));
        assert_eq!(
            monitor
                .rate_history()
                .map(|(_, rate)| rate)
                .collect::<Vec<_>>(),
            [0]
        );
        assert!(!monitor.update_rate(12, start + Duration::from_secs(34)));
        monitor.rate_interval = Duration::from_millis(500);
        assert!(monitor.update_rate(15, start + Duration::from_millis(34500)));
        assert_eq!(monitor.rate, 6);
    }
}

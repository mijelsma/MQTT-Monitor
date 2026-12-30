use std::io;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rumqttc::v5;
use tokio::sync::watch;

use crate::topics::TopicStore;
use crate::{
    BrokerConnection, BrokerProfile, BrowserOptions, ChartSample, MessageDetail, MonitorError,
    MonitorSnapshot, OutlineRequest, Protocol, QoS, TopicHistory,
};

pub(crate) const MAX_PACKET_SIZE: u32 = 8 * 1024 * 1024;
const MIN_RETRY: Duration = Duration::from_millis(300);
const MAX_RETRY: Duration = Duration::from_secs(8);
static NEXT_CLIENT: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Eq, PartialEq)]
#[cfg_attr(feature = "apple", derive(uniffi::Enum))]
pub enum ConnectionState {
    Connecting,
    Subscribing,
    Connected,
    Retrying,
    Disconnected,
    Failed,
}

struct SessionState {
    revision: u64,
    connection: ConnectionState,
    notice: Option<String>,
    topics: TopicStore,
    publisher: Option<Publisher>,
}

#[derive(Clone)]
enum Publisher {
    Mqtt311(rumqttc::AsyncClient),
    Mqtt5(v5::AsyncClient),
}

type SharedState = Arc<Mutex<SessionState>>;

/// The session owns one worker and one broker's topic state. Replacing the
/// session cannot introduce late packets into the new broker's topic tree.
#[cfg_attr(feature = "apple", derive(uniffi::Object))]
pub struct MonitorSession {
    state: SharedState,
    stop: watch::Sender<bool>,
}

#[cfg_attr(feature = "apple", uniffi::export)]
impl MonitorSession {
    #[cfg_attr(feature = "apple", uniffi::constructor)]
    pub fn connect(profile: BrokerProfile) -> Result<Arc<Self>, MonitorError> {
        Self::connect_with(profile.into())
    }

    pub fn disconnect(&self) {
        self.stop.send_replace(true);
    }

    pub fn connection_state(&self) -> ConnectionState {
        self.state.lock().expect("session state lock").connection
    }

    pub fn snapshot(&self, request: OutlineRequest) -> Option<MonitorSnapshot> {
        self.browse(request, BrowserOptions::default())
    }

    pub fn browse(
        &self,
        request: OutlineRequest,
        options: BrowserOptions,
    ) -> Option<MonitorSnapshot> {
        let state = self.state.lock().expect("session state lock");
        if request.since_revision == Some(state.revision) {
            return None;
        }
        Some(state.topics.snapshot(
            state.revision,
            state.connection,
            state.notice.clone(),
            &request,
            options,
        ))
    }

    pub fn clear_topics(&self) {
        let cleared = {
            let mut state = self.state.lock().expect("session state lock");
            state.revision += 1;
            state.topics.clear()
        };
        drop(cleared);
    }

    pub fn detail(&self, id: u32, since_revision: Option<u64>) -> Option<MessageDetail> {
        let message = self
            .state
            .lock()
            .expect("session state lock")
            .topics
            .detail(id, since_revision)?;
        Some(message.into_detail())
    }

    pub fn payload(&self, id: u32, sequence: u64) -> Option<Vec<u8>> {
        let bytes = self
            .state
            .lock()
            .expect("session state lock")
            .topics
            .payload(id, sequence)?;
        Some(bytes.to_vec())
    }

    pub fn detail_at(&self, id: u32, sequence: u64) -> Option<MessageDetail> {
        let message = self
            .state
            .lock()
            .expect("session state lock")
            .topics
            .detail_at(id, sequence)?;
        Some(message.into_detail())
    }

    pub fn history(&self, id: u32, since_revision: Option<u64>) -> Option<TopicHistory> {
        let state = self.state.lock().expect("session state lock");
        (since_revision != Some(state.revision)).then(|| state.topics.history(id, state.revision))
    }

    pub fn chart_samples(&self, topic: String, after: u64) -> Vec<ChartSample> {
        let samples = self
            .state
            .lock()
            .expect("session state lock")
            .topics
            .chart_samples(&topic, after);
        samples.into_iter().map(ChartSample::from).collect()
    }

    /// MQTT 3.1.1 and 5 clear a stored value with an empty retained PUBLISH.
    pub fn clear_retained(&self, topic: String) -> Result<(), MonitorError> {
        self.queue_retained_clear(topic, None).map(|_| ())
    }

    /// Enqueues a publish on the active MQTT connection.
    pub fn publish(
        &self,
        topic: String,
        payload: Vec<u8>,
        qos: QoS,
        retained: bool,
    ) -> Result<(), MonitorError> {
        let state = self.state.lock().expect("session state lock");
        self.enqueue(&state, topic, payload, qos, retained)
    }
}

impl MonitorSession {
    /// Reject a click from a stale inspector before enqueueing the destructive publish.
    pub fn clear_retained_if_current(
        &self,
        topic: String,
        id: u32,
        sequence: u64,
    ) -> Result<bool, MonitorError> {
        self.queue_retained_clear(topic, Some((id, sequence)))
    }

    fn queue_retained_clear(
        &self,
        topic: String,
        expected: Option<(u32, u64)>,
    ) -> Result<bool, MonitorError> {
        let mut state = self.state.lock().expect("session state lock");
        if let Some((id, sequence)) = expected
            && !state.topics.is_current_retained(id, sequence, &topic)
        {
            return Ok(false);
        }
        // Keep the worker from processing our own echo between enqueue and hide.
        self.enqueue(&state, topic.clone(), Vec::new(), QoS::AtLeastOnce, true)?;
        state.topics.hide_cleared_topic(&topic);
        state.revision += 1;
        Ok(true)
    }

    fn enqueue(
        &self,
        state: &SessionState,
        topic: String,
        payload: Vec<u8>,
        qos: QoS,
        retained: bool,
    ) -> Result<(), MonitorError> {
        if topic.is_empty() || topic.len() > u16::MAX as usize || topic.contains(['+', '#', '\0']) {
            return Err(MonitorError::InvalidTopic);
        }
        // The fixed header and properties also count toward the packet limit.
        if topic.len() + payload.len() > MAX_PACKET_SIZE as usize - 16 {
            return Err(MonitorError::PublishTooLarge);
        }
        if *self.stop.borrow() || state.connection != ConnectionState::Connected {
            return Err(MonitorError::NotConnected);
        }
        let publisher = state.publisher.as_ref().ok_or(MonitorError::NotConnected)?;
        let accepted = match publisher {
            Publisher::Mqtt311(client) => client
                .try_publish(topic, qos_v311(qos), retained, payload)
                .is_ok(),
            Publisher::Mqtt5(client) => client
                .try_publish(topic, qos_v5(qos), retained, payload)
                .is_ok(),
        };
        accepted
            .then_some(())
            .ok_or(MonitorError::PublishQueueUnavailable)
    }
}

impl MonitorSession {
    /// Compute on a background worker. Filtering and aggregation happen outside the ingest lock.
    pub fn traffic(&self, query: &crate::TrafficQuery) -> crate::TrafficSnapshot {
        let read = self
            .state
            .lock()
            .expect("session state lock")
            .topics
            .traffic_read(query);
        read.analyze(query)
    }

    /// Check only the supplied paths under one lock, without scanning the topic tree.
    pub fn cleared_topics<'a>(
        &self,
        paths: impl Iterator<Item = &'a str>,
    ) -> std::collections::HashSet<&'a str> {
        let state = self.state.lock().expect("session state lock");
        paths.filter(|path| state.topics.is_cleared(path)).collect()
    }

    pub fn set_traffic_retention(&self, seconds: u32) {
        self.state
            .lock()
            .expect("session state lock")
            .topics
            .traffic
            .set_retention(seconds);
    }

    /// Resolve all topic levels under one lock, including the requested node.
    pub fn traffic_topic_chain(&self, path: &str) -> Option<Vec<u32>> {
        self.state
            .lock()
            .expect("session state lock")
            .topics
            .traffic_topic_chain(path)
    }

    pub fn browse_window(
        &self,
        browser: &mut crate::TopicBrowser,
        request: OutlineRequest,
        options: BrowserOptions,
    ) -> Option<crate::TopicWindow> {
        let state = self.state.lock().expect("session state lock");
        browser.snapshot(
            &state.topics,
            state.revision,
            state.connection,
            state.notice.clone(),
            request,
            options,
        )
    }

    /// Temporarily retain more messages while this topic is selected.
    pub fn set_open_topic(&self, topic: Option<u32>, limit: usize) {
        let mut state = self.state.lock().expect("session state lock");
        state.topics.set_open_topic(topic, limit);
        state.revision += 1;
    }

    pub fn terminal_since(&self, id: u32, after: u64) -> crate::TerminalBatch {
        self.state
            .lock()
            .expect("session state lock")
            .topics
            .terminal_since(id, after)
    }

    pub fn history_preview(
        &self,
        id: u32,
        since_revision: Option<u64>,
    ) -> Option<crate::HistoryPreview> {
        let state = self.state.lock().expect("session state lock");
        (since_revision != Some(state.revision))
            .then(|| state.topics.history_preview(id, state.revision))
    }

    pub fn topic_message_stats(&self, id: u32, samples: usize) -> Option<crate::TopicMessageStats> {
        self.state
            .lock()
            .expect("session state lock")
            .topics
            .topic_message_stats(id, samples)
    }

    pub fn payload_prefix(&self, id: u32, sequence: u64, limit: usize) -> Option<bytes::Bytes> {
        let payload = self
            .state
            .lock()
            .expect("session state lock")
            .topics
            .payload(id, sequence)?;
        Some(payload.slice(..payload.len().min(limit)))
    }

    pub fn topic_path(&self, id: u32) -> Option<String> {
        self.state
            .lock()
            .expect("session state lock")
            .topics
            .topic_path(id)
    }
}

impl MonitorSession {
    pub fn connect_with(profile: BrokerConnection) -> Result<Arc<Self>, MonitorError> {
        let profile = profile.validated()?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| MonitorError::WorkerUnavailable)?;
        let state = Arc::new(Mutex::new(SessionState {
            revision: 1,
            connection: ConnectionState::Connecting,
            notice: None,
            topics: TopicStore::with_subscriptions(profile.subscriptions.clone()),
            publisher: None,
        }));
        let (stop, cancelled) = watch::channel(false);
        let worker_state = state.clone();
        std::thread::Builder::new()
            .name("mqtt-monitor".to_owned())
            .spawn(move || runtime.block_on(run_session(profile, worker_state, cancelled)))
            .map_err(|_| MonitorError::WorkerUnavailable)?;
        Ok(Arc::new(Self { state, stop }))
    }
}

impl Drop for MonitorSession {
    fn drop(&mut self) {
        self.stop.send_replace(true);
    }
}

async fn run_session(
    profile: BrokerConnection,
    state: SharedState,
    mut cancelled: watch::Receiver<bool>,
) {
    let mut delay = MIN_RETRY;
    let id = match (&profile.client_id, profile.random_client_id_suffix) {
        (None, false) => "mqtt-monitor".to_owned(),
        (Some(id), false) => id.clone(),
        (None, true) => client_id(),
        (Some(id), true) => {
            let suffix = client_id();
            format!("{id}_{}", &suffix[3..])
        }
    };
    let transport = match profile
        .tls
        .as_ref()
        .map(crate::TlsOptions::transport)
        .transpose()
    {
        Ok(transport) => transport.unwrap_or_default(),
        Err(error) => {
            set_connection(&state, ConnectionState::Failed, Some(error));
            return;
        }
    };
    loop {
        let failure = tokio::select! {
            _ = cancelled.changed() => break,
            failure = async {
                match profile.protocol {
                    Protocol::Mqtt311 => monitor_v311(&profile, &id, transport.clone(), &state).await,
                    Protocol::Mqtt5 => monitor_v5(&profile, &id, transport.clone(), &state).await,
                }
            } => failure,
        };
        if !failure.retry {
            set_connection(&state, ConnectionState::Failed, Some(failure.message));
            return;
        }
        if state.lock().expect("session state lock").connection == ConnectionState::Connected {
            delay = MIN_RETRY;
        }
        set_connection(&state, ConnectionState::Retrying, Some(failure.message));
        tokio::select! {
            _ = cancelled.changed() => break,
            _ = tokio::time::sleep(delay) => (),
        }
        delay = (delay * 2).min(MAX_RETRY);
        set_connection(&state, ConnectionState::Connecting, None);
    }
    set_connection(&state, ConnectionState::Disconnected, None);
}

struct SessionFailure {
    message: String,
    retry: bool,
}

impl SessionFailure {
    fn rejected(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            retry: false,
        }
    }

    fn transport(error: impl std::fmt::Display) -> Self {
        Self {
            message: error.to_string(),
            retry: true,
        }
    }
}

async fn monitor_v311(
    profile: &BrokerConnection,
    id: &str,
    transport: rumqttc::Transport,
    state: &SharedState,
) -> SessionFailure {
    use rumqttc::{
        AsyncClient, ConnectionError, Event, MqttOptions, Packet, SubscribeFilter,
        SubscribeReasonCode,
    };
    let mut options = MqttOptions::new(id, &profile.host, profile.port);
    options.set_transport(transport);
    options.set_keep_alive(Duration::from_secs(15));
    options.set_max_packet_size(MAX_PACKET_SIZE as usize, MAX_PACKET_SIZE as usize);
    if profile.username.is_some() || profile.password.is_some() {
        options.set_credentials(
            profile.username.as_deref().unwrap_or_default(),
            profile.password.as_deref().unwrap_or_default(),
        );
    }
    let (client, mut events) = AsyncClient::new(options, 8);
    let subscriptions = &profile.subscriptions;
    if !subscriptions.is_empty()
        && let Err(error) = client.try_subscribe_many(subscriptions.iter().map(|subscription| {
            SubscribeFilter::new(subscription.filter.clone(), qos_v311(subscription.qos))
        }))
    {
        return SessionFailure::rejected(error.to_string());
    }
    loop {
        match events.poll().await {
            Ok(Event::Incoming(Packet::ConnAck(_))) if subscriptions.is_empty() => {
                set_connected(state, Publisher::Mqtt311(client.clone()));
            }
            Ok(Event::Incoming(Packet::ConnAck(_))) => {
                set_connection(state, ConnectionState::Subscribing, None)
            }
            Ok(Event::Incoming(Packet::SubAck(ack))) => {
                let rejected = ack
                    .return_codes
                    .iter()
                    .position(|code| !matches!(code, SubscribeReasonCode::Success(_)));
                if let Some(failure) =
                    subscription_failure(profile, ack.return_codes.len(), rejected)
                {
                    return failure;
                }
                set_connected(state, Publisher::Mqtt311(client.clone()));
            }
            Ok(Event::Incoming(Packet::Publish(message))) => {
                ingest(
                    state,
                    &message.topic,
                    message.payload,
                    from_v311(message.qos),
                    message.retain,
                );
            }
            Ok(_) => (),
            Err(error @ (ConnectionError::ConnectionRefused(_) | ConnectionError::Tls(_))) => {
                return SessionFailure::rejected(error.to_string());
            }
            Err(error) => return SessionFailure::transport(error),
        }
    }
}

async fn monitor_v5(
    profile: &BrokerConnection,
    id: &str,
    transport: rumqttc::Transport,
    state: &SharedState,
) -> SessionFailure {
    use v5::mqttbytes::v5::{Filter, Packet, SubscribeReasonCode};
    use v5::{AsyncClient, ConnectionError, Event, MqttOptions};
    let mut options = MqttOptions::new(id, &profile.host, profile.port);
    options.set_transport(transport);
    options.set_keep_alive(Duration::from_secs(15));
    options.set_max_packet_size(Some(MAX_PACKET_SIZE));
    if profile.username.is_some() || profile.password.is_some() {
        options.set_credentials(
            profile.username.as_deref().unwrap_or_default(),
            profile.password.as_deref().unwrap_or_default(),
        );
    }
    let (client, mut events) = AsyncClient::new(options, 8);
    let subscriptions = &profile.subscriptions;
    if !subscriptions.is_empty()
        && let Err(error) =
            client.try_subscribe_many(subscriptions.iter().map(|subscription| {
                Filter::new(subscription.filter.clone(), qos_v5(subscription.qos))
            }))
    {
        return SessionFailure::rejected(error.to_string());
    }
    loop {
        match events.poll().await {
            Ok(Event::Incoming(Packet::ConnAck(_))) if subscriptions.is_empty() => {
                set_connected(state, Publisher::Mqtt5(client.clone()));
            }
            Ok(Event::Incoming(Packet::ConnAck(_))) => {
                set_connection(state, ConnectionState::Subscribing, None)
            }
            Ok(Event::Incoming(Packet::SubAck(ack))) => {
                let rejected = ack
                    .return_codes
                    .iter()
                    .position(|code| !matches!(code, SubscribeReasonCode::Success(_)));
                if let Some(mut failure) =
                    subscription_failure(profile, ack.return_codes.len(), rejected)
                {
                    if let Some(reason) = ack
                        .properties
                        .and_then(|properties| properties.reason_string)
                    {
                        failure.message.push_str(&format!(" {reason}"));
                    }
                    return failure;
                }
                set_connected(state, Publisher::Mqtt5(client.clone()));
            }
            Ok(Event::Incoming(Packet::Publish(message))) => {
                let Ok(topic) = std::str::from_utf8(&message.topic) else {
                    return SessionFailure::transport(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "Broker sent a topic with invalid UTF-8.",
                    ));
                };
                ingest(
                    state,
                    topic,
                    message.payload,
                    from_v5(message.qos),
                    message.retain,
                );
            }
            Ok(_) => (),
            Err(error @ (ConnectionError::ConnectionRefused(_) | ConnectionError::Tls(_))) => {
                return SessionFailure::rejected(error.to_string());
            }
            Err(error) => return SessionFailure::transport(error),
        }
    }
}

fn subscription_failure(
    profile: &BrokerConnection,
    count: usize,
    rejected: Option<usize>,
) -> Option<SessionFailure> {
    if count != profile.subscriptions.len() {
        return Some(SessionFailure::rejected(
            "The broker returned an incomplete subscription acknowledgement.",
        ));
    }
    rejected.map(|index| {
        SessionFailure::rejected(format!(
            "The broker rejected the subscription to {}.",
            profile.subscriptions[index].filter,
        ))
    })
}

fn set_connection(state: &SharedState, connection: ConnectionState, notice: Option<String>) {
    let mut state = state.lock().expect("session state lock");
    state.revision += 1;
    state.connection = connection;
    state.notice = notice;
    state.publisher = None;
}

fn set_connected(state: &SharedState, publisher: Publisher) {
    let mut state = state.lock().expect("session state lock");
    state.revision += 1;
    state.connection = ConnectionState::Connected;
    state.notice = None;
    state.publisher = Some(publisher);
}

fn ingest(state: &SharedState, topic: &str, payload: bytes::Bytes, qos: QoS, retained: bool) {
    let mut state = state.lock().expect("session state lock");
    state.topics.ingest(topic, payload, qos, retained);
    state.revision += 1;
}

fn client_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .subsec_nanos();
    let sequence = NEXT_CLIENT.fetch_add(1, Ordering::Relaxed) as u16;
    format!("mon{:08x}{:08x}{:04x}", std::process::id(), nanos, sequence)
}

fn qos_v311(qos: QoS) -> rumqttc::QoS {
    match qos {
        QoS::AtMostOnce => rumqttc::QoS::AtMostOnce,
        QoS::AtLeastOnce => rumqttc::QoS::AtLeastOnce,
        QoS::ExactlyOnce => rumqttc::QoS::ExactlyOnce,
    }
}

fn from_v311(qos: rumqttc::QoS) -> QoS {
    match qos {
        rumqttc::QoS::AtMostOnce => QoS::AtMostOnce,
        rumqttc::QoS::AtLeastOnce => QoS::AtLeastOnce,
        rumqttc::QoS::ExactlyOnce => QoS::ExactlyOnce,
    }
}

fn qos_v5(qos: QoS) -> v5::mqttbytes::QoS {
    match qos {
        QoS::AtMostOnce => v5::mqttbytes::QoS::AtMostOnce,
        QoS::AtLeastOnce => v5::mqttbytes::QoS::AtLeastOnce,
        QoS::ExactlyOnce => v5::mqttbytes::QoS::ExactlyOnce,
    }
}

fn from_v5(qos: v5::mqttbytes::QoS) -> QoS {
    match qos {
        v5::mqttbytes::QoS::AtMostOnce => QoS::AtMostOnce,
        v5::mqttbytes::QoS::AtLeastOnce => QoS::AtLeastOnce,
        v5::mqttbytes::QoS::ExactlyOnce => QoS::ExactlyOnce,
    }
}

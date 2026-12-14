use std::collections::HashSet;

use thiserror::Error;

use crate::TlsOptions;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "apple", derive(uniffi::Enum))]
pub enum Protocol {
    Mqtt311,
    Mqtt5,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "apple", derive(uniffi::Enum))]
pub enum QoS {
    AtMostOnce,
    AtLeastOnce,
    ExactlyOnce,
}

#[derive(Clone)]
#[cfg_attr(feature = "apple", derive(uniffi::Record))]
pub struct BrokerProfile {
    pub host: String,
    pub port: u16,
    pub protocol: Protocol,
    pub filter: String,
    pub qos: QoS,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Subscription {
    pub filter: String,
    pub qos: QoS,
    /// A per-topic cap. Zero disables history; None uses the shared buffer limit.
    pub history_limit: Option<usize>,
}

impl Subscription {
    pub const MAX_HISTORY: usize = 1000;

    pub fn validated(&self) -> Result<(), MonitorError> {
        if !valid_filter(&self.filter) {
            return Err(MonitorError::InvalidFilter);
        }
        if self
            .history_limit
            .is_some_and(|limit| limit > Self::MAX_HISTORY)
        {
            return Err(MonitorError::InvalidHistoryLimit);
        }
        Ok(())
    }

    pub(crate) fn matches(&self, topic: &str) -> bool {
        let filter = shared_filter(&self.filter).unwrap_or(&self.filter);
        if topic.starts_with('$') && !filter.starts_with('$') {
            return false;
        }
        let mut topic = topic.split('/');
        for level in filter.split('/') {
            if level == "#" {
                return true;
            }
            if !topic
                .next()
                .is_some_and(|part| level == "+" || part == level)
            {
                return false;
            }
        }
        topic.next().is_none()
    }
}

#[derive(Clone, Eq, PartialEq)]
pub struct BrokerConnection {
    pub host: String,
    pub port: u16,
    pub protocol: Protocol,
    pub client_id: Option<String>,
    pub random_client_id_suffix: bool,
    pub username: Option<String>,
    pub password: Option<String>,
    pub tls: Option<TlsOptions>,
    pub subscriptions: Vec<Subscription>,
}

impl From<BrokerProfile> for BrokerConnection {
    fn from(profile: BrokerProfile) -> Self {
        Self {
            host: profile.host,
            port: profile.port,
            protocol: profile.protocol,
            client_id: None,
            random_client_id_suffix: true,
            username: None,
            password: None,
            tls: None,
            subscriptions: vec![Subscription {
                filter: profile.filter,
                qos: profile.qos,
                history_limit: None,
            }],
        }
    }
}

impl BrokerConnection {
    pub fn validated(mut self) -> Result<Self, MonitorError> {
        normalize_host(&mut self.host, self.port)?;
        if self.client_id.as_ref().is_some_and(|id| {
            id.trim().is_empty() || id.contains('\0') || id.len() > u16::MAX as usize - 24
        }) {
            return Err(MonitorError::InvalidClientId);
        }
        if self
            .username
            .as_ref()
            .is_some_and(|name| name.contains('\0') || name.len() > u16::MAX as usize)
            || self
                .password
                .as_ref()
                .is_some_and(|password| password.len() > u16::MAX as usize)
        {
            return Err(MonitorError::InvalidCredentials);
        }
        let mut filters = HashSet::new();
        for subscription in &self.subscriptions {
            subscription.validated()?;
            if !filters.insert(&subscription.filter) {
                return Err(MonitorError::DuplicateFilter);
            }
        }
        Ok(self)
    }
}

#[derive(Debug, Error)]
#[cfg_attr(feature = "apple", derive(uniffi::Error))]
pub enum MonitorError {
    #[error("Enter a broker hostname or IP address.")]
    InvalidHost,
    #[error("Enter a port between 1 and 65535.")]
    InvalidPort,
    #[error("Enter a valid MQTT topic filter. Use + or # as a complete level.")]
    InvalidFilter,
    #[error("A subscription already uses this topic filter.")]
    DuplicateFilter,
    #[error("Enter a valid MQTT client ID.")]
    InvalidClientId,
    #[error(
        "The username or password exceeds MQTT limits, or the username contains a null character."
    )]
    InvalidCredentials,
    #[error("Choose a history limit between 1 and 1000 messages, or disable history.")]
    InvalidHistoryLimit,
    #[error("Could not start the MQTT worker.")]
    WorkerUnavailable,
    #[error("Choose a nonempty topic name without MQTT wildcards.")]
    InvalidTopic,
    #[error("This message exceeds the MQTT packet limit.")]
    PublishTooLarge,
    #[error("Connect to a broker before publishing.")]
    NotConnected,
    #[error("The publish queue is unavailable. Try again when the broker is connected.")]
    PublishQueueUnavailable,
}

impl BrokerProfile {
    pub fn validated(mut self) -> Result<Self, MonitorError> {
        normalize_host(&mut self.host, self.port)?;
        if !valid_filter(&self.filter) {
            return Err(MonitorError::InvalidFilter);
        }
        Ok(self)
    }
}

fn normalize_host(host: &mut String, port: u16) -> Result<(), MonitorError> {
    let value = host.trim();
    let value = value
        .strip_prefix('[')
        .and_then(|host| host.strip_suffix(']'))
        .unwrap_or(value);
    if value.is_empty() || value.contains(['/', '\0']) || value.chars().any(char::is_whitespace) {
        return Err(MonitorError::InvalidHost);
    }
    if port == 0 {
        return Err(MonitorError::InvalidPort);
    }
    *host = value.to_owned();
    Ok(())
}

fn shared_filter(filter: &str) -> Option<&str> {
    let (group, filter) = filter.strip_prefix("$share/")?.split_once('/')?;
    (!group.is_empty()
        && !group.contains(['+', '#'])
        && !filter.is_empty()
        && !filter.starts_with("$share/"))
    .then_some(filter)
}

fn valid_filter(filter: &str) -> bool {
    if filter.is_empty() || filter.len() > u16::MAX as usize || filter.contains('\0') {
        return false;
    }
    let filter = if filter.starts_with("$share/") {
        let Some(filter) = shared_filter(filter) else {
            return false;
        };
        filter
    } else {
        filter
    };
    let mut levels = filter.split('/').peekable();
    while let Some(level) = levels.next() {
        match level {
            "+" => (),
            "#" if levels.peek().is_none() => (),
            _ if level.contains(['+', '#']) => return false,
            _ => (),
        }
    }
    true
}

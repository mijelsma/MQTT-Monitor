use thiserror::Error;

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

#[derive(Debug, Error)]
#[cfg_attr(feature = "apple", derive(uniffi::Error))]
pub enum MonitorError {
    #[error("Enter a broker hostname or IP address.")]
    InvalidHost,
    #[error("Enter a port between 1 and 65535.")]
    InvalidPort,
    #[error("Enter a valid MQTT topic filter. Use + or # as a complete level.")]
    InvalidFilter,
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
        let host = self.host.trim();
        // Accept an IPv6 literal typed with the brackets used in a broker URL.
        let host = host
            .strip_prefix('[')
            .and_then(|host| host.strip_suffix(']'))
            .unwrap_or(host);
        if host.is_empty() || host.contains(['/', '\0']) || host.chars().any(char::is_whitespace) {
            return Err(MonitorError::InvalidHost);
        }
        if self.port == 0 {
            return Err(MonitorError::InvalidPort);
        }
        if !valid_filter(&self.filter) {
            return Err(MonitorError::InvalidFilter);
        }
        self.host = host.to_owned();
        Ok(self)
    }
}

fn valid_filter(filter: &str) -> bool {
    if filter.is_empty() || filter.len() > u16::MAX as usize || filter.contains('\0') {
        return false;
    }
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

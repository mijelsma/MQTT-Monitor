mod broker;
mod session;
mod tls;
mod topic_query;
mod topics;

pub use broker::{BrokerConnection, BrokerProfile, MonitorError, Protocol, QoS, Subscription};
pub use session::{ConnectionState, MonitorSession};
pub use tls::TlsOptions;
pub use topic_query::{BrowserOptions, MatchMode, SearchScope};
pub use topics::{
    ChartSample, HistoryEntry, HistoryPreview, HistoryPreviewEntry, LiveTopicRow, MessageDetail,
    MonitorSnapshot, OutlineRequest, TopicBrowser, TopicHistory, TopicMessageStats,
    TopicOutlineRow, TopicRow, TopicWindow,
};

#[cfg(feature = "apple")]
uniffi::setup_scaffolding!();

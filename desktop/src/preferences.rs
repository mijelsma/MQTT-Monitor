use crate::i18n::tr;
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use directories::ProjectDirs;
use mqtt_monitor::{
    BrokerConnection, MatchMode, Protocol, QoS, SearchScope, Subscription, TlsOptions,
};
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

/// Stored as plain text in settings.json. Keep it out of debug logs.
#[derive(Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(transparent)]
pub struct FilePassword(pub String);
impl std::fmt::Debug for FilePassword {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("[redacted]")
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct Broker {
    pub name: String,
    pub host: String,
    pub port: u16,
    pub mqtt5: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub startup_override: Option<StartupConnection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    pub client_id: Option<String>,
    pub random_client_id_suffix: bool,
    pub username: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub password_ref: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub password: Option<FilePassword>,
    pub tls: bool,
    pub verify_server: bool,
    pub root_ca: Option<PathBuf>,
    pub client_certificate: Option<PathBuf>,
    pub client_key: Option<PathBuf>,
    pub subscriptions: Option<Vec<BrokerSubscription>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub shortcuts: Vec<PublishDraft>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub variables: BTreeMap<String, String>,
    // The Rust port originally saved a single filter and QoS on the profile.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub filter: String,
    pub qos: u8,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct BrokerSubscription {
    pub filter: String,
    pub name: String,
    pub qos: u8,
    pub history_limit: Option<usize>,
}

impl BrokerSubscription {
    pub fn subscription(&self) -> Subscription {
        Subscription {
            filter: self.filter.clone(),
            qos: qos(self.qos),
            history_limit: self.history_limit,
        }
    }

    pub fn label(&self) -> &str {
        if self.name.is_empty() {
            &self.filter
        } else {
            &self.name
        }
    }

    pub fn history_label(&self) -> String {
        match self.history_limit {
            None => tr("Shared history").into(),
            Some(0) => tr("History off").into(),
            Some(limit) => crate::i18n::localized!("History · {limit}", "Historie · {limit}"),
        }
    }
}

impl Default for Broker {
    fn default() -> Self {
        Self {
            name: "Local broker".into(),
            host: "127.0.0.1".into(),
            port: 1884,
            mqtt5: true,
            startup_override: None,
            group: None,
            client_id: None,
            random_client_id_suffix: true,
            username: None,
            password_ref: None,
            password: None,
            tls: false,
            verify_server: true,
            root_ca: None,
            client_certificate: None,
            client_key: None,
            subscriptions: None,
            shortcuts: Vec::new(),
            variables: BTreeMap::new(),
            filter: "#".into(),
            qos: 1,
        }
    }
}

impl Broker {
    pub fn subscriptions(&self) -> std::borrow::Cow<'_, [BrokerSubscription]> {
        self.subscriptions.as_deref().map_or_else(
            || {
                std::borrow::Cow::Owned(vec![BrokerSubscription {
                    filter: self.filter.clone(),
                    name: String::new(),
                    qos: self.qos,
                    history_limit: None,
                }])
            },
            std::borrow::Cow::Borrowed,
        )
    }

    pub fn saved_password(&self) -> Result<Option<String>> {
        match (&self.password, &self.password_ref) {
            (Some(value), None) => Ok(Some(value.0.clone())),
            (None, Some(reference)) => crate::credentials::read(reference).map(Some),
            (None, None) => Ok(None),
            (Some(_), Some(_)) => anyhow::bail!("Ambiguous broker password storage"),
        }
    }

    pub fn connection(&self, password: Option<String>) -> BrokerConnection {
        BrokerConnection {
            host: self.host.clone(),
            port: self.port,
            protocol: if self.mqtt5 {
                Protocol::Mqtt5
            } else {
                Protocol::Mqtt311
            },
            client_id: self.client_id.clone(),
            random_client_id_suffix: self.random_client_id_suffix,
            username: self.username.clone(),
            password,
            tls: self.tls.then(|| TlsOptions {
                verify_server: self.verify_server,
                root_ca: self.root_ca.clone(),
                client_certificate: self.client_certificate.clone(),
                client_key: self.client_key.clone(),
            }),
            subscriptions: self
                .subscriptions()
                .iter()
                .map(BrokerSubscription::subscription)
                .collect(),
        }
    }

    pub fn endpoint(&self) -> String {
        let scheme = if self.tls { "mqtts" } else { "mqtt" };
        if self.host.contains(':') && !self.host.starts_with('[') {
            format!("{scheme}://[{}]:{}", self.host, self.port)
        } else {
            format!("{scheme}://{}:{}", self.host, self.port)
        }
    }
}

pub fn qos(value: u8) -> QoS {
    match value {
        2 => QoS::ExactlyOnce,
        1 => QoS::AtLeastOnce,
        _ => QoS::AtMostOnce,
    }
}

pub fn qos_level(value: QoS) -> u8 {
    match value {
        QoS::ExactlyOnce => 2,
        QoS::AtLeastOnce => 1,
        QoS::AtMostOnce => 0,
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Appearance {
    #[default]
    Dark,
    Light,
    System,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemePreset {
    #[default]
    Graphite,
    Slate,
    Forest,
    Sand,
    Obsidian,
    Iris,
    Lagoon,
    Rose,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TopicPulse {
    Brief,
    #[default]
    Standard,
    Extended,
}

impl TopicPulse {
    pub fn millis(self) -> u64 {
        match self {
            Self::Brief => 250,
            Self::Standard => 500,
            Self::Extended => 1000,
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    #[default]
    Topic,
    Preview,
    Both,
}

impl Scope {
    pub const ALL: [Self; 3] = [Self::Topic, Self::Preview, Self::Both];

    pub fn name(self) -> &'static str {
        match self {
            Self::Topic => "Topic",
            Self::Preview => tr("Message preview"),
            Self::Both => tr("Topic + message"),
        }
    }
}

impl From<Scope> for SearchScope {
    fn from(value: Scope) -> Self {
        match value {
            Scope::Topic => Self::Topic,
            Scope::Preview => Self::PayloadPreview,
            Scope::Both => Self::Both,
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WordMatch {
    #[default]
    All,
    Any,
}

impl WordMatch {
    pub fn name(self) -> &'static str {
        match self {
            Self::All => tr("All words"),
            Self::Any => tr("Any words"),
        }
    }
}

impl From<WordMatch> for MatchMode {
    fn from(value: WordMatch) -> Self {
        match value {
            WordMatch::All => Self::AllWords,
            WordMatch::Any => Self::AnyWord,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct PublishDraft {
    pub topic: String,
    pub payload: String,
    pub qos: u8,
    pub retained: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StartupConnection {
    // Older versions saved "connect" for the selected broker only.
    #[default]
    #[serde(rename = "connect")]
    Selected,
    #[serde(rename = "connect_all")]
    Connect,
    Last,
    Disconnected,
}

impl StartupConnection {
    pub fn label(self) -> &'static str {
        match self {
            Self::Selected => tr("Selected broker"),
            Self::Connect => tr("Connect"),
            Self::Last => tr("Last status"),
            Self::Disconnected => tr("Start offline"),
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ChartStyle {
    #[default]
    Line,
    Bars,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ChartWindow {
    #[default]
    Auto,
    Minute,
    FiveMinutes,
    FifteenMinutes,
}

impl ChartWindow {
    pub const ALL: [Self; 4] = [
        Self::Auto,
        Self::Minute,
        Self::FiveMinutes,
        Self::FifteenMinutes,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => tr("Auto"),
            Self::Minute => "1 min",
            Self::FiveMinutes => "5 min",
            Self::FifteenMinutes => "15 min",
        }
    }

    pub fn millis(self) -> u64 {
        match self {
            Self::Minute => 60_000,
            Self::Auto | Self::FiveMinutes => 300_000,
            Self::FifteenMinutes => 900_000,
        }
    }
}

#[derive(Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct ChartSource {
    pub title: String,
    pub topic: String,
    pub pointer: String,
    pub unit: String,
    pub style: ChartStyle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TerminalJson {
    Original,
    Pretty,
    Minified,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TrafficView {
    #[default]
    Flow,
    Heatmap,
    Statistics,
}

impl TrafficView {
    pub const ALL: [Self; 3] = [Self::Flow, Self::Heatmap, Self::Statistics];
    pub fn label(self) -> &'static str {
        match self {
            Self::Flow => "Flow",
            Self::Heatmap => "Heatmap",
            Self::Statistics => tr("Statistics"),
        }
    }
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(default)]
pub struct TrafficSettings {
    pub view: TrafficView,
    pub window_secs: u32,
    pub retention_secs: u32,
    pub max_nodes: usize,
    pub packets: bool,
    pub refresh_ms: u64,
}

impl Default for TrafficSettings {
    fn default() -> Self {
        Self {
            view: TrafficView::Flow,
            window_secs: 300,
            retention_secs: 3600,
            max_nodes: 50,
            packets: true,
            refresh_ms: 1000,
        }
    }
}

impl TrafficSettings {
    pub fn normalize(&mut self) {
        self.retention_secs = self.retention_secs.clamp(60, 3600);
        self.window_secs = self.window_secs.clamp(1, self.retention_secs);
        self.max_nodes = self.max_nodes.clamp(10, 200);
        self.refresh_ms = self.refresh_ms.clamp(250, 5000);
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct Preferences {
    pub traffic: TrafficSettings,
    pub brokers: Vec<Broker>,
    pub active: usize,
    pub startup_connection: StartupConnection,
    pub connected_brokers: Vec<usize>,
    pub default_mqtt5: bool,
    pub check_updates: bool,
    pub beta_updates: bool,
    pub language: crate::i18n::Language,
    pub appearance: Appearance,
    pub accent_color: u32,
    pub theme_preset: ThemePreset,
    pub compact_rows: bool,
    pub show_previews: bool,
    pub topic_activity: bool,
    pub topic_pulse: TopicPulse,
    pub highlight_selection: bool,
    pub show_counts: bool,
    pub show_status: bool,
    pub show_rate_graph: bool,
    pub animations: bool,
    pub animation_speed: u8,
    pub rate_samples: u8,
    pub rate_interval_ms: u64,
    pub subscribe_qos: u8,
    pub subscription_history: bool,
    pub subscription_retention: usize,
    pub open_topic_history: usize,
    // Keep the former History and Shortcuts slots for compatibility with saved layouts.
    pub default_panels: [bool; 4],
    pub last_panels: Option<[bool; 4]>,
    pub confirm_clear_retained: bool,
    pub json_line_numbers: bool,
    pub json_inline_array_max_items: usize,
    pub json_minified: bool,
    pub terminal_wrap: bool,
    pub terminal_json: TerminalJson,
    pub default_payload_bytes: bool,
    pub default_scope: Scope,
    pub default_match: WordMatch,
    pub default_publish_qos: u8,
    pub split_fraction: f32,
    pub shortcuts: Vec<PublishDraft>,
    pub variables: BTreeMap<String, String>,
    pub chart_window: ChartWindow,
    pub charts: BTreeMap<String, Vec<ChartSource>>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            brokers: vec![Broker::default()],
            active: 0,
            startup_connection: StartupConnection::Selected,
            connected_brokers: Vec::new(),
            default_mqtt5: true,
            check_updates: true,
            beta_updates: false,
            language: Default::default(),
            appearance: Appearance::Dark,
            accent_color: 0x3B82F6,
            theme_preset: ThemePreset::default(),
            compact_rows: false,
            show_previews: true,
            topic_activity: true,
            topic_pulse: TopicPulse::default(),
            highlight_selection: true,
            show_counts: true,
            show_status: true,
            show_rate_graph: true,
            animations: true,
            animation_speed: 50,
            rate_samples: 10,
            traffic: TrafficSettings::default(),
            rate_interval_ms: 1000,
            subscribe_qos: 1,
            subscription_history: true,
            subscription_retention: 10,
            open_topic_history: Self::DEFAULT_OPEN_TOPIC_HISTORY,
            default_panels: [true, false, false, false],
            last_panels: None,
            confirm_clear_retained: true,
            json_line_numbers: true,
            json_inline_array_max_items: 1,
            json_minified: false,
            terminal_wrap: true,
            terminal_json: TerminalJson::Original,
            default_payload_bytes: false,
            default_scope: Scope::Both,
            default_match: WordMatch::Any,
            default_publish_qos: 0,
            split_fraction: 0.5,
            shortcuts: Vec::new(),
            variables: BTreeMap::new(),
            chart_window: ChartWindow::default(),
            charts: BTreeMap::new(),
        }
    }
}

impl Preferences {
    pub const MAX_INLINE_ARRAY_ITEMS: usize = 10;
    pub const DEFAULT_OPEN_TOPIC_HISTORY: usize = 5_000;

    pub(crate) fn merge_inspector_panels(&mut self) {
        for panels in std::iter::once(&mut self.default_panels).chain(self.last_panels.iter_mut()) {
            panels[0] |= panels[1];
            panels[1] = false;
            panels[2] |= panels[3];
            panels[3] = false;
        }
    }

    fn normalize(&mut self) {
        if self.brokers.is_empty() {
            self.brokers.push(Broker::default());
        }
        for broker in &mut self.brokers {
            broker.group = broker.group.take().and_then(|group| {
                let group = group.trim();
                (!group.is_empty()).then(|| group.to_owned())
            });
        }
        self.active = self.active.min(self.brokers.len() - 1);
        self.connected_brokers
            .retain(|index| *index < self.brokers.len());
        self.connected_brokers.sort_unstable();
        self.connected_brokers.dedup();
        self.split_fraction = self.split_fraction.clamp(0.25, 0.75);
        self.rate_samples = self.rate_samples.clamp(2, 50);
        self.traffic.normalize();
        self.rate_interval_ms = self.rate_interval_ms.clamp(500, 5000);
        self.animation_speed = self.animation_speed.min(100);
        self.default_publish_qos = self.default_publish_qos.min(2);
        self.subscribe_qos = self.subscribe_qos.min(2);
        self.subscription_retention = self
            .subscription_retention
            .clamp(1, mqtt_monitor::Subscription::MAX_HISTORY);
        self.json_inline_array_max_items = self
            .json_inline_array_max_items
            .clamp(1, Preferences::MAX_INLINE_ARRAY_ITEMS);
        self.open_topic_history = self
            .open_topic_history
            .min(mqtt_monitor::MAX_OPEN_TOPIC_HISTORY);
    }

    pub fn connects_at_startup(&self, index: usize) -> bool {
        let Some(broker) = self.brokers.get(index) else {
            return false;
        };
        match broker.startup_override.unwrap_or(self.startup_connection) {
            StartupConnection::Selected => self.active == index,
            StartupConnection::Connect => true,
            StartupConnection::Last => self.connected_brokers.contains(&index),
            StartupConnection::Disconnected => false,
        }
    }

    pub fn startup_targets(&self) -> Vec<usize> {
        (0..self.brokers.len())
            .filter(|&index| self.connects_at_startup(index))
            .collect()
    }

    pub fn broker(&self) -> &Broker {
        &self.brokers[self.active]
    }

    pub fn visible_shortcuts(&self) -> impl Iterator<Item = &PublishDraft> {
        self.shortcuts.iter().chain(&self.broker().shortcuts)
    }

    pub fn variable(&self, key: &str) -> Option<&String> {
        self.broker()
            .variables
            .get(key)
            .or_else(|| self.variables.get(key))
    }

    pub fn broker_groups(&self) -> Vec<(Option<String>, Vec<usize>)> {
        let mut groups: Vec<(Option<String>, Vec<usize>)> = Vec::new();
        for (index, broker) in self.brokers.iter().enumerate() {
            let group = broker
                .group
                .as_deref()
                .map(str::trim)
                .filter(|name| !name.is_empty());
            if let Some((_, indices)) = groups.iter_mut().find(|(name, _)| match (name, group) {
                (Some(existing), Some(group)) => existing.eq_ignore_ascii_case(group),
                (None, None) => true,
                _ => false,
            }) {
                indices.push(index);
            } else {
                groups.push((group.map(str::to_owned), vec![index]));
            }
        }
        groups.sort_by(|(left, _), (right, _)| match (left, right) {
            (Some(left), Some(right)) => left.to_lowercase().cmp(&right.to_lowercase()),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        });
        groups
    }

    pub fn validate_broker(&self, candidate: &Broker, editing: Option<usize>) -> Result<()> {
        ensure!(!candidate.name.is_empty(), tr("Enter a broker name."));
        ensure!(
            !self
                .brokers
                .iter()
                .enumerate()
                .any(|(index, broker)| Some(index) != editing
                    && broker.name.eq_ignore_ascii_case(&candidate.name)),
            tr("A broker already uses that name.")
        );
        candidate.connection(None).validated()?;
        Ok(())
    }

    pub fn interpolate(&self, mut source: &str) -> Result<String> {
        let mut output = String::new();
        while let Some((literal, rest)) = source.split_once("${") {
            output.push_str(literal);
            let Some((key, value)) = rest.split_once('}') else {
                anyhow::bail!(tr("Close the variable reference with a brace."));
            };
            let replacement = self.variable(key).with_context(|| {
                crate::i18n::localized!(
                    "Set the variable {key} in Settings first.",
                    "Stel eerst de variabele {key} in via Instellingen."
                )
            })?;
            output.push_str(replacement);
            source = value;
        }
        output.push_str(source);
        Ok(output)
    }
}

mod transfer;

pub struct PreferenceStore(PathBuf);

impl PreferenceStore {
    #[cfg(test)]
    pub(crate) fn for_test(path: PathBuf) -> Self {
        Self(path)
    }

    pub fn open() -> Result<Self> {
        let dirs =
            directories::BaseDirs::new().context(tr("No settings directory is available."))?;
        Ok(Self(
            dirs.config_dir().join("MQTT Monitor").join("settings.json"),
        ))
    }

    // Only consult the former development directory on first launch. Never
    // replace an existing profile or remove the original file.
    fn import_previous(&self, previous: &Path) -> Result<Option<Preferences>> {
        if self.0.try_exists()? || !previous.try_exists()? {
            return Ok(None);
        }
        let bytes = fs::read(previous)?;
        let prefs =
            serde_json::from_slice(&bytes).context(tr("The settings file could not be read."))?;
        let folder = self.0.parent().context(tr("Missing settings directory."))?;
        fs::create_dir_all(folder)?;
        let mut file = NamedTempFile::new_in(folder)?;
        file.write_all(&bytes)?;
        file.as_file().sync_all()?;
        file.persist_noclobber(&self.0)?;
        Ok(Some(prefs))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn read(&self) -> Result<Preferences> {
        let mut preferences: Preferences = match fs::read(&self.0) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .context(tr("The settings file could not be read."))?,
            Err(error)
                if error.kind() == io::ErrorKind::NotFound
                    && Self::open().is_ok_and(|standard| standard.0 == self.0) =>
            {
                let previous = ProjectDirs::from("com", "Michel Jelsma", "MQTT Monitor GPUI")
                    .context(tr("No settings directory is available."))?;
                if let Some(imported) =
                    self.import_previous(&previous.config_dir().join("settings.json"))?
                {
                    imported
                } else if let Some(imported) = crate::flutter_migration::load_from_flutter()? {
                    self.write(&imported)?;
                    imported
                } else {
                    Preferences::default()
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Preferences::default(),
            Err(error) => return Err(error.into()),
        };
        preferences.normalize();
        Ok(preferences)
    }

    /// Only after resolving a legacy password for a connection. Keep the
    /// reference for a retry if the atomic settings write fails.
    pub fn migrate_password(
        &self,
        prefs: &mut Preferences,
        index: usize,
        password: &str,
    ) -> Result<()> {
        let mut next = prefs.clone();
        let profile = &mut next.brokers[index];
        profile.password = Some(FilePassword(password.to_owned()));
        profile.password_ref = None;
        self.write(&next)
            .context(tr("Could not save the broker profile."))?;
        *prefs = next;
        Ok(())
    }

    pub fn write(&self, preferences: &Preferences) -> Result<()> {
        Self::write_json(&self.0, preferences)
    }

    fn write_json(path: &Path, value: &impl Serialize) -> Result<()> {
        let folder = path.parent().context(tr("Missing settings directory."))?;
        fs::create_dir_all(folder)?;
        let mut temporary = NamedTempFile::new_in(folder)?;
        serde_json::to_writer_pretty(temporary.as_file_mut(), value)?;
        temporary.write_all(b"\n")?;
        temporary.as_file().sync_all()?;
        temporary.persist(path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn previous_settings_are_imported_once_without_overwriting_either_profile() {
        let temp = tempfile::tempdir().unwrap();
        let old = temp.path().join("old.json");
        let store = PreferenceStore(temp.path().join("MQTT Monitor/settings.json"));
        fs::write(&old, b"invalid").unwrap();
        assert!(store.import_previous(&old).is_err());
        assert!(!store.path().exists());
        let data = br#"{"brokers":[{"name":"Studio"}],"unknownField":true}"#;
        fs::write(&old, data).unwrap();
        let imported = store.import_previous(&old).unwrap().unwrap();
        assert_eq!(imported.broker().name, "Studio");
        assert_eq!(fs::read(store.path()).unwrap(), data);
        let mut current = store.read().unwrap();
        current.brokers[0].name = "Current".into();
        store.write(&current).unwrap();
        assert!(store.import_previous(&old).unwrap().is_none());
        assert_eq!(store.read().unwrap().broker().name, "Current");
        assert_eq!(fs::read(&old).unwrap(), data);
    }

    #[test]
    fn legacy_password_migration_retries_until_the_settings_are_persisted() {
        let dir = tempfile::tempdir().unwrap();
        let mut prefs = Preferences::default();
        prefs.brokers[0].password_ref =
            Some("flutter-keychain:mqtt-monitor.broker.YQ==.password".into());
        let broken = PreferenceStore(dir.path().into());
        assert!(broken.migrate_password(&mut prefs, 0, " secret ").is_err());
        assert!(prefs.broker().password_ref.is_some());
        assert!(prefs.broker().password.is_none());
        let store = PreferenceStore(dir.path().join("settings.json"));
        store.migrate_password(&mut prefs, 0, " secret ").unwrap();
        let saved = store.read().unwrap();
        assert_eq!(
            saved.broker().saved_password().unwrap().as_deref(),
            Some(" secret ")
        );
        assert!(saved.broker().password_ref.is_none());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                store.path().metadata().unwrap().permissions().mode() & 0o077,
                0
            );
        }
    }

    #[test]
    fn the_old_single_filter_becomes_a_subscription_without_changing_its_qos() {
        let broker: Broker = serde_json::from_str(
            r#"{
            "name":"Test","host":"localhost","port":1883,"mqtt5":false,
            "filter":"site/+/temperature","qos":2
        }"#,
        )
        .unwrap();
        let connection = broker.connection(None).validated().unwrap();
        assert_eq!(connection.protocol, Protocol::Mqtt311);
        assert!(connection.tls.is_none());
        assert_eq!(connection.subscriptions.len(), 1);
        assert_eq!(connection.subscriptions[0].filter, "site/+/temperature");
        assert_eq!(connection.subscriptions[0].qos, QoS::ExactlyOnce);
        assert_eq!(connection.subscriptions[0].history_limit, None);
    }

    #[test]
    fn pre_theme_settings_keep_the_existing_appearance_and_behavior() {
        let settings: Preferences =
            serde_json::from_str(r#"{"appearance":"light","accent_color":123456}"#).unwrap();

        assert!(settings.appearance == Appearance::Light);
        assert_eq!(settings.accent_color, 123456);
        assert!(settings.theme_preset == ThemePreset::Graphite);
        assert_eq!(settings.topic_pulse.millis(), 500);
        assert!(settings.highlight_selection);
        assert!(settings.show_rate_graph);
        assert!(settings.confirm_clear_retained);
        assert!(settings.json_line_numbers);
        assert_eq!(settings.json_inline_array_max_items, 1);
        assert!(!settings.json_minified);
        assert!(settings.terminal_wrap);
        assert_eq!(settings.terminal_json, TerminalJson::Original);
        assert_eq!(settings.last_panels, None);
        assert!(!settings.default_payload_bytes);
        assert_eq!(settings.startup_connection, StartupConnection::Selected);
        assert!(settings.default_mqtt5);
        assert!(settings.connected_brokers.is_empty());
    }

    #[test]
    fn startup_modes_and_exceptions_resolve_per_broker() {
        use StartupConnection::*;
        let mut settings: Preferences = serde_json::from_str(
            r#"{"startup_connection":"connect","active":2,"brokers":[{},{},{},{},{}],"connected_brokers":[1,3]}"#,
        ).unwrap();
        assert_eq!(settings.startup_targets(), [2]);
        settings.startup_connection = Connect;
        assert_eq!(settings.startup_targets(), [0, 1, 2, 3, 4]);
        settings.startup_connection = Last;
        assert_eq!(settings.startup_targets(), [1, 3]);
        settings.startup_connection = Disconnected;
        assert!(settings.startup_targets().is_empty());

        settings.brokers[0].startup_override = Some(Connect);
        settings.brokers[1].startup_override = Some(Disconnected);
        settings.brokers[2].startup_override = Some(Last);
        settings.brokers[3].startup_override = Some(Last);
        assert_eq!(settings.startup_targets(), [0, 3]);
        settings.startup_connection = Connect;
        let saved = serde_json::to_string(&settings).unwrap();
        let restored: Preferences = serde_json::from_str(&saved).unwrap();
        assert_eq!(restored.startup_targets(), [0, 3, 4]);
        settings.brokers[1].startup_override = None;
        assert_eq!(settings.startup_targets(), [0, 1, 3, 4]);
    }

    #[test]
    fn startup_preferences_restore_valid_broker_connections() {
        let directory = tempfile::tempdir().unwrap();
        let storage = PreferenceStore(directory.path().join("settings.json"));
        let mut settings = Preferences::default();
        settings.brokers.push(Broker {
            name: "Second broker".into(),
            ..Broker::default()
        });
        settings.startup_connection = StartupConnection::Last;
        settings.connected_brokers = vec![1, 0, 1, 99];
        settings.default_mqtt5 = false;
        storage.write(&settings).unwrap();

        let reopened = storage.read().unwrap();
        assert!(reopened.startup_connection == StartupConnection::Last);
        assert_eq!(reopened.connected_brokers, [0, 1]);
        assert!(!reopened.default_mqtt5);
    }

    #[test]
    fn broker_groups_are_sorted_and_legacy_colors_are_ignored() {
        let legacy: Broker = serde_json::from_str(
            r#"{"name":"Old","host":"localhost","color":16711680,"group":"  Office  "}"#,
        )
        .unwrap();
        assert_eq!(legacy.group.as_deref(), Some("  Office  "));
        assert!(!serde_json::to_string(&legacy).unwrap().contains("color"));

        let mut settings = Preferences::default();
        settings.brokers[0].name = "Ungrouped".into();
        settings.brokers.push(Broker {
            group: Some("Home".into()),
            ..Broker::default()
        });
        settings.brokers.push(Broker {
            group: Some("office".into()),
            ..Broker::default()
        });
        settings.brokers.push(Broker {
            group: Some("home".into()),
            ..Broker::default()
        });
        assert_eq!(
            settings.broker_groups(),
            vec![
                (Some("Home".into()), vec![1, 3]),
                (Some("office".into()), vec![2]),
                (None, vec![0]),
            ]
        );
    }

    #[test]
    fn settings_round_trip_and_variable_values_are_literal() {
        let directory = tempfile::tempdir().unwrap();
        let storage = PreferenceStore(directory.path().join("settings.json"));
        let mut settings = storage.read().unwrap();
        settings.appearance = Appearance::Light;
        settings.language = crate::i18n::Language::Dutch;
        settings.animation_speed = 80;
        settings.open_topic_history = 10_000;
        settings.theme_preset = ThemePreset::Forest;
        settings.topic_pulse = TopicPulse::Extended;
        settings.last_panels = Some([true, true, false, false]);
        settings.confirm_clear_retained = false;
        settings.json_line_numbers = false;
        settings.json_inline_array_max_items = 6;
        settings.json_minified = true;
        settings.terminal_wrap = false;
        settings.terminal_json = TerminalJson::Minified;
        settings.default_panels[2] = true;
        settings
            .variables
            .insert("site".into(), "test/${untouched}".into());
        storage.write(&settings).unwrap();

        let reopened = storage.read().unwrap();
        assert!(reopened.appearance == Appearance::Light);
        assert_eq!(reopened.language, crate::i18n::Language::Dutch);
        assert_eq!(reopened.animation_speed, 80);
        assert_eq!(reopened.open_topic_history, 10_000);
        assert!(reopened.theme_preset == ThemePreset::Forest);
        assert_eq!(reopened.topic_pulse.millis(), 1000);
        assert_eq!(reopened.last_panels, Some([true, true, false, false]));
        assert!(!reopened.confirm_clear_retained);
        assert!(!reopened.json_line_numbers);
        assert_eq!(reopened.json_inline_array_max_items, 6);
        assert!(reopened.json_minified);
        assert!(!reopened.terminal_wrap);
        assert_eq!(reopened.terminal_json, TerminalJson::Minified);
        assert!(reopened.default_panels[2]);
        assert_eq!(
            reopened.interpolate("lab/${site}/temp").unwrap(),
            "lab/test/${untouched}/temp"
        );
        assert!(reopened.interpolate("lab/${missing}/temp").is_err());
    }
}

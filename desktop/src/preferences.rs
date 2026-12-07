use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use directories::ProjectDirs;
use mqtt_monitor::{BrokerProfile, MatchMode, Protocol, QoS, SearchScope};
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Broker {
    pub name: String,
    pub host: String,
    pub port: u16,
    pub filter: String,
    pub mqtt5: bool,
    pub qos: u8,
}

impl Default for Broker {
    fn default() -> Self {
        Self {
            name: "Local broker".into(),
            host: "127.0.0.1".into(),
            port: 1884,
            filter: "#".into(),
            mqtt5: true,
            qos: 1,
        }
    }
}

impl Broker {
    pub fn profile(&self) -> BrokerProfile {
        BrokerProfile {
            host: self.host.clone(),
            port: self.port,
            filter: self.filter.clone(),
            protocol: if self.mqtt5 {
                Protocol::Mqtt5
            } else {
                Protocol::Mqtt311
            },
            qos: qos(self.qos),
        }
    }

    pub fn endpoint(&self) -> String {
        if self.host.contains(':') && !self.host.starts_with('[') {
            format!("mqtt://[{}]:{}", self.host, self.port)
        } else {
            format!("mqtt://{}:{}", self.host, self.port)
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
            Self::Preview => "Preview",
            Self::Both => "Both",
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
            Self::All => "All words",
            Self::Any => "Any word",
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

#[derive(Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct PublishDraft {
    pub topic: String,
    pub payload: String,
    pub qos: u8,
    pub retained: bool,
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
            Self::Auto => "Auto",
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

#[derive(Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct Preferences {
    pub brokers: Vec<Broker>,
    pub active: usize,
    pub appearance: Appearance,
    pub accent_color: u32,
    pub compact_rows: bool,
    pub show_previews: bool,
    pub topic_activity: bool,
    pub show_counts: bool,
    pub show_status: bool,
    pub animations: bool,
    pub animation_speed: u8,
    pub rate_samples: u8,
    pub default_panels: [bool; 4],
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
            appearance: Appearance::Dark,
            accent_color: 0x3B82F6,
            compact_rows: false,
            show_previews: true,
            topic_activity: true,
            show_counts: true,
            show_status: true,
            animations: true,
            animation_speed: 50,
            rate_samples: 10,
            default_panels: [true, false, false, false],
            default_scope: Scope::Topic,
            default_match: WordMatch::All,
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
    pub fn broker(&self) -> &Broker {
        &self.brokers[self.active]
    }

    pub fn validate_broker(&self, candidate: &Broker, editing: Option<usize>) -> Result<()> {
        ensure!(!candidate.name.is_empty(), "Enter a broker name.");
        ensure!(
            !self
                .brokers
                .iter()
                .enumerate()
                .any(|(index, broker)| Some(index) != editing
                    && broker.name.eq_ignore_ascii_case(&candidate.name)),
            "A broker already uses that name."
        );
        candidate.profile().validated()?;
        Ok(())
    }

    pub fn interpolate(&self, mut source: &str) -> Result<String> {
        let mut output = String::new();
        while let Some((literal, rest)) = source.split_once("${") {
            output.push_str(literal);
            let Some((key, value)) = rest.split_once('}') else {
                anyhow::bail!("Close the variable reference with a brace.");
            };
            let replacement = self
                .variables
                .get(key)
                .with_context(|| format!("Set the variable {key} in Settings first."))?;
            output.push_str(replacement);
            source = value;
        }
        output.push_str(source);
        Ok(output)
    }
}

pub struct PreferenceStore(PathBuf);

impl PreferenceStore {
    pub fn open() -> Result<Self> {
        let config = ProjectDirs::from("com", "Michel Jelsma", "MQTT Monitor GPUI")
            .context("No settings directory is available.")?;
        Ok(Self(config.config_dir().join("settings.json")))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn read(&self) -> Result<Preferences> {
        let mut preferences: Preferences = match fs::read(&self.0) {
            Ok(bytes) => {
                serde_json::from_slice(&bytes).context("The settings file could not be read.")?
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Preferences::default(),
            Err(error) => return Err(error.into()),
        };
        if preferences.brokers.is_empty() {
            preferences.brokers.push(Broker::default());
        }
        preferences.active = preferences.active.min(preferences.brokers.len() - 1);
        preferences.split_fraction = preferences.split_fraction.clamp(0.25, 0.75);
        preferences.rate_samples = preferences.rate_samples.clamp(2, 50);
        Ok(preferences)
    }

    pub fn write(&self, preferences: &Preferences) -> Result<()> {
        let folder = self.0.parent().context("Missing settings directory.")?;
        fs::create_dir_all(folder)?;
        let mut temporary = NamedTempFile::new_in(folder)?;
        serde_json::to_writer_pretty(temporary.as_file_mut(), preferences)?;
        temporary.write_all(b"\n")?;
        temporary.as_file().sync_all()?;
        temporary.persist(&self.0)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip_and_variable_values_are_literal() {
        let directory = tempfile::tempdir().unwrap();
        let storage = PreferenceStore(directory.path().join("settings.json"));
        let mut settings = storage.read().unwrap();
        settings.appearance = Appearance::Light;
        settings.animation_speed = 80;
        settings.default_panels[2] = true;
        settings
            .variables
            .insert("site".into(), "test/${untouched}".into());
        storage.write(&settings).unwrap();

        let reopened = storage.read().unwrap();
        assert!(reopened.appearance == Appearance::Light);
        assert_eq!(reopened.animation_speed, 80);
        assert!(reopened.default_panels[2]);
        assert_eq!(
            reopened.interpolate("lab/${site}/temp").unwrap(),
            "lab/test/${untouched}/temp"
        );
        assert!(reopened.interpolate("lab/${missing}/temp").is_err());
    }
}

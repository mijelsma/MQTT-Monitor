//! One-time, read-only import of the Flutter app's desktop preferences.
//! The original plist and Keychain entries remain owned by Flutter.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde_json::Value;

use crate::credentials::FLUTTER_REFERENCE_PREFIX;
use crate::preferences::{
    Appearance, Broker, BrokerSubscription, ChartSource, ChartStyle, Preferences, PublishDraft,
    Scope, StartupConnection, TopicPulse, WordMatch,
};

#[cfg(target_os = "macos")]
const BUNDLE: &str = "com.micheljelsma.mqttmonitor.plist";
const MAX_PLIST_BYTES: u64 = 16 * 1024 * 1024;

#[cfg(target_os = "macos")]
pub fn load_from_flutter() -> Result<Option<Preferences>> {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        return Ok(None);
    };
    let candidates = [
        home.join("Library/Preferences").join(BUNDLE),
        home.join("Library/Containers/com.micheljelsma.mqttmonitor/Data/Library/Preferences")
            .join(BUNDLE),
    ];
    let mut last_error = None;
    for path in candidates {
        if !path.exists() {
            continue;
        }
        match read_plist(&path).and_then(|value| convert(&value)) {
            Ok(Some(preferences)) => return Ok(Some(preferences)),
            Ok(None) => continue,
            Err(error) => {
                last_error = Some(error.context(format!("Could not import {}", path.display())))
            }
        }
    }
    if let Some(error) = last_error {
        Err(error)
    } else {
        Ok(None)
    }
}

#[cfg(windows)]
pub(crate) fn windows_appdata() -> Result<PathBuf> {
    Ok(directories::BaseDirs::new()
        .context("Missing application data folder")?
        .data_dir()
        .to_path_buf())
}

#[cfg(windows)]
pub(crate) fn windows_flutter_dir(appdata: &Path) -> PathBuf {
    // shared_preferences_windows uses its own provider, unlike secure storage.
    appdata.join("Michel Jelsma").join("MQTT Monitor")
}

#[cfg(windows)]
pub fn load_from_flutter() -> Result<Option<Preferences>> {
    let path = windows_flutter_dir(&windows_appdata()?).join("shared_preferences.json");
    if !path.try_exists()? {
        return Ok(None);
    }
    anyhow::ensure!(
        path.metadata()?.len() <= MAX_PLIST_BYTES,
        "The Flutter settings file is too large."
    );
    convert(&serde_json::from_slice(&std::fs::read(path)?)?)
}

#[cfg(all(test, not(any(target_os = "macos", windows))))]
pub fn load_from_flutter() -> Result<Option<Preferences>> {
    Ok(None)
}

#[cfg(target_os = "macos")]
fn read_plist(path: &Path) -> Result<Value> {
    let metadata = std::fs::metadata(path)?;
    if metadata.len() > MAX_PLIST_BYTES {
        bail!("The Flutter preferences file is too large to import.");
    }
    // AppKit can add binary data alongside Flutter settings, which prevents
    // plutil from exporting the whole plist as JSON. Read only Flutter keys.
    let mut prefs = plist::Value::from_file(path).context("Invalid Flutter preferences format")?;
    let entries = prefs
        .as_dictionary_mut()
        .context("Expected a Flutter preferences dictionary")?;
    entries.retain(|key, _| key.starts_with("flutter."));
    Ok(serde_json::to_value(entries)?)
}

fn field<'a>(data: &'a Value, key: &str) -> Option<&'a Value> {
    data.get(format!("flutter.{key}"))
}

fn text<'a>(data: &'a Value, key: &str) -> Option<&'a str> {
    field(data, key)?.as_str()
}

fn boolean(data: &Value, key: &str) -> Option<bool> {
    field(data, key)?.as_bool()
}

fn number(data: &Value, key: &str) -> Option<u64> {
    field(data, key)?.as_u64()
}

fn string_field<'a>(data: &'a Value, key: &str) -> Option<&'a str> {
    data.get(key)?.as_str()
}

fn optional_path(data: &Value, key: &str) -> Option<PathBuf> {
    string_field(data, key)
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
}

fn convert(plist: &Value) -> Result<Option<Preferences>> {
    let has_flutter_settings = plist
        .as_object()
        .is_some_and(|settings| settings.keys().any(|key| key.starts_with("flutter.")));
    if !has_flutter_settings {
        return Ok(None);
    }
    let profiles: Value = match field(plist, "broker.profiles") {
        Some(Value::String(raw)) => {
            serde_json::from_str(raw).context("Invalid Flutter broker profiles")?
        }
        Some(_) => bail!("Flutter broker profiles have an invalid format."),
        None => Value::Array(Vec::new()),
    };
    let profiles = profiles
        .as_array()
        .context("Flutter broker profiles are not a list")?;
    let mut preferences = Preferences::default();
    preferences.beta_updates = boolean(plist, "settings.trackBetaReleases").unwrap_or(false);
    preferences.language = match text(plist, "settings.language") {
        Some("nl") => crate::i18n::Language::Dutch,
        Some("en") => crate::i18n::Language::English,
        _ => Default::default(),
    };
    let mut brokers = Vec::new();
    let mut broker_ids = BTreeMap::new();
    for profile in profiles {
        let Some(name) = string_field(profile, "name")
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let Some(host) = string_field(profile, "host")
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let Some(port) = profile
            .get("port")
            .map_or(Some(1883), Value::as_u64)
            .and_then(|port| u16::try_from(port).ok())
            .filter(|port| *port > 0)
        else {
            continue;
        };
        let mut unique_name = name.to_owned();
        let mut suffix = 2;
        while brokers
            .iter()
            .any(|broker: &Broker| broker.name.eq_ignore_ascii_case(&unique_name))
        {
            unique_name = format!("{name} ({suffix})");
            suffix += 1;
        }
        let subscriptions = profile
            .get("subscriptions")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| {
                        let filter = string_field(item, "topic")?.trim();
                        if filter.is_empty() {
                            return None;
                        }
                        let qos = item.get("qos").and_then(Value::as_u64).unwrap_or(0).min(2) as u8;
                        let history = item.get("history");
                        let history_limit = if history
                            .and_then(|h| h.get("enabled"))
                            .and_then(Value::as_bool)
                            == Some(false)
                        {
                            Some(0)
                        } else {
                            Some(
                                history
                                    .and_then(|h| h.get("retention"))
                                    .and_then(Value::as_u64)
                                    .unwrap_or(10)
                                    .clamp(1, mqtt_monitor::Subscription::MAX_HISTORY as u64)
                                    as usize,
                            )
                        };
                        Some(BrokerSubscription {
                            filter: filter.to_owned(),
                            name: string_field(item, "name").unwrap_or("").to_owned(),
                            qos,
                            history_limit,
                        })
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let certificates = profile.get("clientCertificates").unwrap_or(&Value::Null);
        let broker = Broker {
            name: unique_name.clone(),
            host: host.to_owned(),
            port,
            mqtt5: string_field(profile, "protocolVersion") == Some("v5"),
            group: None,
            startup_override: None,
            client_id: string_field(profile, "clientId").map(str::to_owned),
            random_client_id_suffix: profile
                .get("randomClientIdSuffix")
                .and_then(Value::as_bool)
                .unwrap_or(true),
            username: string_field(profile, "username").map(str::to_owned),
            password: None,
            password_ref: string_field(profile, "passwordReference")
                .filter(|reference| !reference.is_empty())
                .map(|reference| format!("{FLUTTER_REFERENCE_PREFIX}{reference}")),
            tls: profile
                .get("useSSL")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            verify_server: profile
                .get("validateCertificates")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            root_ca: optional_path(certificates, "rootCaPath"),
            client_certificate: optional_path(certificates, "clientCertificatePath"),
            client_key: optional_path(certificates, "clientPrivateKeyPath"),
            subscriptions: Some(subscriptions),
            shortcuts: Vec::new(),
            variables: BTreeMap::new(),
            filter: "#".into(),
            qos: 0,
        };
        if let Some(id) = string_field(profile, "id") {
            broker_ids.insert(id.to_owned(), unique_name);
        }
        brokers.push(broker);
    }
    if !profiles.is_empty() && brokers.is_empty() {
        bail!("No valid Flutter broker profiles could be imported.");
    }
    if !brokers.is_empty() {
        preferences.brokers = brokers;
        if let Some(active_id) = text(plist, "broker.activeProfileId") {
            if let Some(active) = preferences
                .brokers
                .iter()
                .position(|broker| broker_ids.get(active_id) == Some(&broker.name))
            {
                preferences.active = active;
            }
        }
    }

    preferences.startup_connection = match text(plist, "settings.startupConnection") {
        Some("lastStatus") => StartupConnection::Last,
        Some("stayDisconnected") => StartupConnection::Disconnected,
        _ => StartupConnection::Selected,
    };
    if boolean(plist, "mqtt.connectionRequested").unwrap_or(true) {
        preferences.connected_brokers = vec![preferences.active];
    }
    preferences.default_mqtt5 = text(plist, "settings.defaultBrokerProtocol") != Some("v311");
    preferences.appearance = match text(plist, "settings.themeMode") {
        Some("light") => Appearance::Light,
        Some("dark") => Appearance::Dark,
        _ => Appearance::System,
    };
    if let Some(color) = number(plist, "settings.accentColor") {
        preferences.accent_color = (color & 0x00ff_ffff) as u32;
    }
    preferences.compact_rows = text(plist, "settings.density") == Some("compact");
    if let Some(value) = boolean(plist, "settings.showTopicPayloadPreview") {
        preferences.show_previews = value;
    }
    if let Some(value) = boolean(plist, "settings.showActivity") {
        preferences.topic_activity = value;
    }
    if let Some(value) = boolean(plist, "settings.disableSelectionHighlight") {
        preferences.highlight_selection = !value;
    }
    if let Some(value) = boolean(plist, "settings.showTopicBadges") {
        preferences.show_counts = value;
    }
    if let Some(value) = boolean(plist, "settings.showStatusBar") {
        preferences.show_status = value;
    }
    if let Some(value) = boolean(plist, "settings.sidebarAnimationsEnabled") {
        preferences.animations = value;
    }
    if let Some(value) = number(plist, "settings.sidebarAnimationSpeed") {
        preferences.animation_speed = value.min(100) as u8;
    }
    if let Some(value) = number(plist, "settings.messageRateSampleSize") {
        preferences.rate_samples = value.clamp(2, 50) as u8;
    }
    if let Some(value) = number(plist, "settings.jsonInlineArrayMaxItems") {
        preferences.json_inline_array_max_items =
            value.clamp(1, Preferences::MAX_INLINE_ARRAY_ITEMS as u64) as usize;
    }
    if let Some(value) = number(plist, "settings.pulseFadeMs") {
        preferences.topic_pulse = if value < 375 {
            TopicPulse::Brief
        } else if value < 750 {
            TopicPulse::Standard
        } else {
            TopicPulse::Extended
        };
    }
    if let Some(value) = number(plist, "settings.rateIntervalMs") {
        preferences.rate_interval_ms = value.clamp(500, 5000);
    }
    let qos_default = |key: &str, fallback: u8| match text(plist, key) {
        Some("qos0") => 0,
        Some("qos1") => 1,
        Some("qos2") => 2,
        Some("lastUsed") => number(plist, "settings.lastUsedQos").unwrap_or(1).min(2) as u8,
        _ => number(plist, key).map_or(fallback, |q| q.min(2) as u8),
    };
    preferences.subscribe_qos = qos_default("settings.defaultSubscribeQos", 0);
    if let Some(value) = boolean(plist, "settings.newSubscriptionHistoryEnabled") {
        preferences.subscription_history = value;
    }
    if let Some(value) = number(plist, "settings.newSubscriptionHistoryRetention") {
        preferences.subscription_retention =
            value.clamp(1, mqtt_monitor::Subscription::MAX_HISTORY as u64) as usize;
    }
    preferences.default_publish_qos = qos_default("settings.defaultPublishQos", 1);
    preferences.default_scope = match text(plist, "settings.defaultSearchScope") {
        Some("topic") => Scope::Topic,
        Some("value") => Scope::Preview,
        _ => Scope::Both,
    };
    preferences.default_match = match text(plist, "settings.defaultSearchMatchMode") {
        Some("all") => WordMatch::All,
        _ => WordMatch::Any,
    };
    for (index, key) in ["Detail", "History", "Publish", "Shortcuts"]
        .iter()
        .enumerate()
    {
        let default_key = format!("settings.defaultSidebar{key}");
        if let Some(mode) = text(plist, &default_key) {
            preferences.default_panels[index] = mode != "collapsed";
        }
        if boolean(plist, "settings.persistLayout").unwrap_or(true) {
            let layout_key = format!("layout.sidebar{key}Collapsed");
            if let Some(collapsed) = boolean(plist, &layout_key) {
                preferences
                    .last_panels
                    .get_or_insert(preferences.default_panels)[index] = !collapsed;
            }
        }
    }
    if boolean(plist, "settings.persistLayout").unwrap_or(true) {
        if let Some(ratio) = field(plist, "layout.monitorSplitRatio").and_then(Value::as_f64) {
            if ratio.is_finite() {
                preferences.split_fraction = (ratio as f32).clamp(0.25, 0.75);
            }
        }
    }

    // Each broker owns its copy. A deleted or unknown scope must never
    // become a global shortcut or a substitution on an unrelated broker.
    let scope = |item: &Value| -> Option<Vec<usize>> {
        let ids = item.get("brokerIds")?;
        if ids.as_array().is_some_and(Vec::is_empty) {
            return None;
        }
        Some(
            ids.as_array()
                .into_iter()
                .flatten()
                .filter_map(|id| {
                    let name = broker_ids.get(id.as_str()?)?;
                    preferences
                        .brokers
                        .iter()
                        .position(|broker| &broker.name == name)
                })
                .collect(),
        )
    };
    let mut scoped_shortcuts = Vec::new();
    let mut scoped_variables = Vec::new();
    if let Some(raw) = text(plist, "shortcuts.items") {
        let items: Vec<Value> = serde_json::from_str(raw).context("Invalid Flutter shortcuts")?;
        for item in &items {
            let Some(topic) = string_field(item, "topic") else {
                continue;
            };
            let draft = PublishDraft {
                topic: topic.to_owned(),
                payload: string_field(item, "payload").unwrap_or("").to_owned(),
                qos: item.get("qos").and_then(Value::as_u64).unwrap_or(0).min(2) as u8,
                retained: item.get("retain").and_then(Value::as_bool).unwrap_or(false),
            };
            match scope(item) {
                Some(indices) => scoped_shortcuts.push((indices, draft)),
                None => preferences.shortcuts.push(draft),
            }
        }
    }
    if let Some(raw) = text(plist, "variables.snapshot") {
        let snapshot: Value = serde_json::from_str(raw).context("Invalid Flutter variables")?;
        if let (Some(defs), Some(values)) = (
            snapshot.get("definitions").and_then(Value::as_array),
            snapshot.get("values").and_then(Value::as_object),
        ) {
            for def in defs {
                let Some(name) = string_field(def, "name") else {
                    continue;
                };
                let Some(value) = values.get(name).and_then(Value::as_str) else {
                    continue;
                };
                match scope(def) {
                    Some(indices) => {
                        scoped_variables.push((indices, name.to_owned(), value.to_owned()))
                    }
                    None => {
                        preferences
                            .variables
                            .insert(name.to_owned(), value.to_owned());
                    }
                }
            }
        }
    }
    for (indices, draft) in scoped_shortcuts {
        for index in indices {
            preferences.brokers[index].shortcuts.push(draft.clone());
        }
    }
    for (indices, name, value) in scoped_variables {
        for index in indices {
            preferences.brokers[index]
                .variables
                .insert(name.clone(), value.clone());
        }
    }
    for (id, name) in broker_ids {
        let key = format!("dashboard.cards.{id}");
        let Some(raw) = text(plist, &key) else {
            continue;
        };
        let Ok(Value::Array(cards)) = serde_json::from_str::<Value>(raw) else {
            continue;
        };
        let charts: Vec<_> = cards
            .iter()
            .filter_map(|card| {
                let topic = string_field(card, "topic")?.to_owned();
                let title = string_field(card, "displayName")
                    .unwrap_or(&topic)
                    .to_owned();
                let pointer =
                    json_path_to_pointer(string_field(card, "jsonKeyPath").unwrap_or(""))?;
                Some(ChartSource {
                    title,
                    topic,
                    pointer,
                    unit: string_field(card, "unit").unwrap_or("").to_owned(),
                    style: if string_field(card, "chartType") == Some("bar") {
                        ChartStyle::Bars
                    } else {
                        ChartStyle::Line
                    },
                })
            })
            .collect();
        if !charts.is_empty() {
            preferences.charts.insert(name, charts);
        }
    }
    Ok(Some(preferences))
}

fn json_path_to_pointer(path: &str) -> Option<String> {
    if path.is_empty() {
        return Some(String::new());
    }
    let mut pointer = String::new();
    let mut rest = path;
    let mut after_segment = false;
    while !rest.is_empty() {
        if let Some(next) = rest.strip_prefix('.') {
            if !after_segment || next.is_empty() {
                return None;
            }
            rest = next;
            after_segment = false;
            continue;
        }
        if let Some(next) = rest.strip_prefix('[') {
            let end = next.find(']')?;
            let index = &next[..end];
            if index.is_empty() || !index.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            push_segment(&mut pointer, index);
            rest = &next[end + 1..];
        } else {
            let end = rest.find(['.', '[', ']']).unwrap_or(rest.len());
            if end == 0 {
                return None;
            }
            push_segment(&mut pointer, &rest[..end]);
            rest = &rest[end..];
        }
        after_segment = true;
    }
    Some(pointer)
}

fn push_segment(pointer: &mut String, segment: &str) {
    pointer.push('/');
    pointer.push_str(&segment.replace('~', "~0").replace('/', "~1"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_profiles_without_copying_secrets_or_surrendering_history_policy() {
        let plist = serde_json::json!({
            "flutter.broker.profiles": serde_json::json!([{
                "id":"one", "name":"Production", "host":"example.org", "port":8883,
                "protocolVersion":"v5", "useSSL":true, "validateCertificates":true,
                "passwordReference":"old-secret-ref", "clientCertificates":{"rootCaPath":"/tmp/ca.pem"},
                "subscriptions":[{"topic":"site/+", "qos":2, "history":{"enabled":false,"retention":10}}]
            }]).to_string(),
            "flutter.broker.activeProfileId":"one",
            "flutter.settings.startupConnection":"lastStatus",
            "flutter.mqtt.connectionRequested":false,
            "flutter.settings.themeMode":"light",
            "flutter.settings.accentColor":4281558681_u64,
            "flutter.dashboard.cards.one": serde_json::json!([{
                "topic":"site/temperature", "displayName":"Temperature", "jsonKeyPath":"sensor[0].value", "chartType":"bar"
            }]).to_string()
        });
        let imported = convert(&plist).unwrap().unwrap();
        assert_eq!(imported.brokers.len(), 1);
        assert_eq!(
            imported.brokers[0].password_ref.as_deref(),
            Some("flutter-keychain:old-secret-ref")
        );
        assert_eq!(
            imported.brokers[0].subscriptions.as_ref().unwrap()[0].history_limit,
            Some(0)
        );
        assert!(imported.brokers[0].tls);
        assert!(matches!(
            imported.startup_connection,
            StartupConnection::Last
        ));
        assert!(imported.connected_brokers.is_empty());
        assert!(matches!(imported.appearance, Appearance::Light));
        assert_eq!(imported.charts["Production"][0].pointer, "/sensor/0/value");
        assert!(matches!(
            imported.charts["Production"][0].style,
            ChartStyle::Bars
        ));
    }

    #[test]
    fn scoped_entries_follow_only_the_selected_broker() {
        let plist = serde_json::json!({
            "flutter.broker.profiles":serde_json::json!([{"id":"a","name":"First","host":"a.test"},{"id":"b","name":"Second","host":"b.test"}]).to_string(),
            "flutter.shortcuts.items":serde_json::json!([{"brokerIds":["a"],"topic":"private"},{"brokerIds":[],"topic":"global"}]).to_string(),
            "flutter.variables.snapshot":serde_json::json!({"definitions":[{"name":"serial","brokerIds":["a"]}],"values":{"serial":"001"}}).to_string()
        });
        let mut prefs = convert(&plist).unwrap().unwrap();
        assert_eq!(prefs.visible_shortcuts().count(), 2);
        assert_eq!(prefs.variable("serial").unwrap(), "001");
        prefs.active = 1;
        assert_eq!(prefs.visible_shortcuts().count(), 1);
        assert!(prefs.variable("serial").is_none());
    }

    #[test]
    fn keeps_scoped_shortcuts_out_of_global_publish_actions() {
        let plist = serde_json::json!({
            "flutter.broker.profiles":"[]",
            "flutter.shortcuts.items":serde_json::json!([
                {"topic":"global","brokerIds":[],"qos":1},
                {"topic":"private","brokerIds":["one"],"qos":1}
            ]).to_string()
        });
        let imported = convert(&plist).unwrap().unwrap();
        assert_eq!(imported.shortcuts.len(), 1);
        assert_eq!(imported.shortcuts[0].topic, "global");
    }

    #[test]
    fn imports_preferences_without_saved_broker_profiles() {
        let plist = serde_json::json!({
            "flutter.settings.themeMode":"light",
            "flutter.settings.language":"nl",
            "flutter.settings.rateIntervalMs":2500,
            "flutter.settings.defaultSubscribeQos":"qos2",
            "flutter.settings.defaultPublishQos":"lastUsed",
            "flutter.settings.lastUsedQos":0,
            "flutter.settings.newSubscriptionHistoryEnabled":false,
            "flutter.settings.newSubscriptionHistoryRetention":75,
            "flutter.settings.jsonInlineArrayMaxItems": 4
        });
        let imported = convert(&plist).unwrap().unwrap();
        assert!(matches!(imported.appearance, Appearance::Light));
        assert_eq!(imported.language, crate::i18n::Language::Dutch);
        assert_eq!(imported.json_inline_array_max_items, 4);
        assert_eq!(imported.rate_interval_ms, 2500);
        assert_eq!(imported.subscribe_qos, 2);
        assert_eq!(imported.default_publish_qos, 0);
        assert!(!imported.subscription_history);
        assert_eq!(imported.subscription_retention, 75);
        assert_eq!(imported.brokers.len(), 1);
    }

    #[test]
    fn a_profile_without_subscriptions_does_not_subscribe_to_everything() {
        let plist = serde_json::json!({
            "flutter.broker.profiles": serde_json::json!([{
                "id":"one", "name":"Empty", "host":"example.org"
            }]).to_string()
        });
        let imported = convert(&plist).unwrap().unwrap();
        assert_eq!(imported.brokers[0].port, 1883);
        assert!(imported.brokers[0].subscriptions().is_empty());
    }

    #[test]
    fn preserves_flutter_history_retention_up_to_one_thousand() {
        let plist = serde_json::json!({
            "flutter.broker.profiles": serde_json::json!([{
                "id":"one", "name":"History", "host":"example.org", "port":1883,
                "subscriptions":[{"topic":"events/#", "qos":1, "history":{"enabled":true,"retention":750}}]
            }]).to_string()
        });
        let imported = convert(&plist).unwrap().unwrap();
        assert_eq!(
            imported.brokers[0].subscriptions()[0].history_limit,
            Some(750)
        );
        assert!(imported.brokers[0].connection(None).validated().is_ok());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn reads_a_flutter_plist_without_changing_it() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join(BUNDLE);
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>flutter.broker.profiles</key><string>[]</string>
<key>flutter.settings.themeMode</key><string>dark</string>
<key>NSWindowData</key><data>AAECAwQ=</data>
</dict></plist>"#;
        std::fs::write(&path, xml).unwrap();
        let imported = convert(&read_plist(&path).unwrap()).unwrap().unwrap();
        assert!(matches!(imported.appearance, Appearance::Dark));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), xml);
        let plist = plist::Value::from_file(&path).unwrap();
        plist.to_file_binary(&path).unwrap();
        let data = read_plist(&path).unwrap();
        assert!(data.get("NSWindowData").is_none());
        assert_eq!(text(&data, "settings.themeMode"), Some("dark"));
    }
}

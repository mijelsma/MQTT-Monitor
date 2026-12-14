//! Foreground heartbeat and session totals for the alternate benchmark build.
use std::io::{self, Write};
use std::time::{Duration, Instant};

use gpui::{Context, ScrollStrategy, Window};
use mqtt_monitor::ConnectionState;
use serde_json::json;

use crate::panel_motion::Panel;
use crate::preferences::{
    Broker, ChartSource, Preferences, PublishDraft, Scope, StartupConnection,
};
use crate::workspace::{Page, Workspace};

#[path = "interaction.rs"]
mod interaction;
pub use interaction::InteractionProbe;

const BEAT: Duration = Duration::from_millis(50);
const REPORT: Duration = Duration::from_millis(250);

pub fn workspace(window: &mut Window, cx: &mut Context<Workspace>) -> Option<Workspace> {
    let port = std::env::var("MQTT_MONITOR_CAPACITY_PORT").ok()?;
    let scene = std::env::var("MQTT_MONITOR_PROFILE_MODE").unwrap_or_default();
    let (query, scope) = match scene.as_str() {
        "topic-search" => ("capacity".to_owned(), Scope::Topic),
        "payload-search" => ("value".to_owned(), Scope::Preview),
        _ => (
            std::env::var("MQTT_MONITOR_CAPACITY_QUERY").unwrap_or_default(),
            Scope::Topic,
        ),
    };
    let expanded = std::env::var("MQTT_MONITOR_CAPACITY_EXPANDED").as_deref() == Ok("1");
    let scroll = std::env::var("MQTT_MONITOR_CAPACITY_SCROLL").as_deref() == Ok("1");
    let seed = std::env::var("MQTT_MONITOR_CAPACITY_SEED")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or_default();
    let publish_size = std::env::var("MQTT_MONITOR_PROFILE_PUBLISH_BYTES")
        .ok()
        .map(|value| value.parse::<usize>().expect("publish payload size"));
    let graph_count = match scene.as_str() {
        "dashboard-1" => 1,
        "dashboard-20" => 20,
        _ => 0,
    };
    let broker_name = "Local performance broker";
    let mut preferences = Preferences {
        brokers: vec![Broker {
            name: broker_name.to_owned(),
            port: port.parse().expect("benchmark broker port"),
            filter: "capacity/#".to_owned(),
            ..Broker::default()
        }],
        default_scope: scope,
        startup_connection: StartupConnection::Disconnected,
        ..Preferences::default()
    };
    if graph_count > 0 {
        let charts = (0..graph_count)
            .map(|index| ChartSource {
                title: format!("Device {index}"),
                topic: format!("capacity/live/device-{index:05}"),
                pointer: "/value".to_owned(),
                ..ChartSource::default()
            })
            .collect();
        preferences.charts.insert(broker_name.to_owned(), charts);
    }
    let mut view = Workspace::from_preferences(window, cx, None, preferences, None);
    view.interactions = InteractionProbe::new(&scene);
    view.monitor.query = query.clone();
    view.search
        .update(cx, |input, cx| input.set_value(query, window, cx));
    view.connect(cx);
    if expanded {
        view.monitor.set_expanded(true);
    }

    let executor = cx.background_executor().clone();
    cx.spawn_in(window, async move |entity, cx| {
        let mut last_beat = Instant::now();
        let mut last_report = last_beat;
        let mut lag_us = Vec::new();
        let mut jumps = 0;
        let mut draft_us = None;
        let mut publish_attempts = 0;
        loop {
            executor.timer(BEAT).await;
            let now = Instant::now();
            lag_us.push((now - last_beat).saturating_sub(BEAT).as_micros() as u64);
            last_beat = now;
            if now - last_report < REPORT {
                continue;
            }
            last_report = now;
            let Ok(report) = entity.update_in(cx, |view, window, cx| {
                let snapshot = view.monitor.snapshot.as_ref();
                let received = snapshot.map_or(0, |snapshot| snapshot.received);
                let topics = snapshot.map_or(0, |snapshot| snapshot.topics);
                let untracked = snapshot.map_or(0, |snapshot| snapshot.untracked_messages);
                let buffered_bytes = snapshot.map_or(0, |snapshot| snapshot.buffered_bytes);
                let rows = view.monitor.outline.len();
                let mut publish_us = None;
                let mut publish_queued = None;
                if let Some(size) = publish_size
                    && received > seed
                    && publish_attempts < 16
                {
                    if draft_us.is_none() {
                        let prefix = r#"{"value":21.5,"reading":""#;
                        let suffix = r#""}"#;
                        let payload = format!(
                            "{prefix}{}{suffix}",
                            "x".repeat(size - prefix.len() - suffix.len())
                        );
                        let started = Instant::now();
                        view.load_draft(
                            PublishDraft {
                                topic: "profile/outbound".into(),
                                payload,
                                qos: 1,
                                retained: false,
                            },
                            window,
                            cx,
                        );
                        view.set_publish_format(true, cx);
                        draft_us = Some(started.elapsed().as_micros() as u64);
                    }
                    let started = Instant::now();
                    view.publish(cx);
                    publish_us = Some(started.elapsed().as_micros() as u64);
                    publish_queued = Some(view.notice.as_ref().is_some_and(|(_, error)| !error));
                    publish_attempts += 1;
                }
                if received >= seed && received > 0 {
                    if graph_count > 0 && view.page != Page::Dashboard {
                        view.navigate(Page::Dashboard, window, cx);
                    }
                    if matches!(scene.as_str(), "detail" | "history")
                        && view.monitor.selected.is_none()
                        && let Some(id) = view
                            .monitor
                            .outline
                            .iter()
                            .find(|row| row.label.as_ref() == "device-00000")
                            .map(|row| row.id)
                    {
                        view.choose_topic(id, false, window, cx);
                        if scene == "history" {
                            view.show_panel(Panel::History, true, cx);
                        }
                    }
                }
                if scroll && received > seed && rows > 50 {
                    jumps += 1;
                    let top = (rows - 40) * (jumps % 5) / 4;
                    view.tree_scroll
                        .scroll_to_item_strict(top, ScrollStrategy::Top);
                    cx.notify();
                }
                let scenario_ready = match scene.as_str() {
                    "detail" => view.monitor.detail.is_some(),
                    "history" => view.monitor.history.is_some(),
                    "dashboard-1" | "dashboard-20" => view.page == Page::Dashboard,
                    _ => true,
                };
                let (interaction_attempts, interaction_us) = if received > seed
                    && let Some(mut probe) = view.interactions.take()
                {
                    let result = probe.report(view, window, cx);
                    view.interactions = Some(probe);
                    result
                } else {
                    (0, Vec::new())
                };
                json!({
                    "probe": true,
                    "connected": view.monitor.connection() == ConnectionState::Connected,
                    "received": received,
                    "visibleRows": rows,
                    "scrollJumps": jumps,
                    "topics": topics,
                    "untracked": untracked,
                    "bufferedBytes": buffered_bytes,
                    "interactionAttempts": interaction_attempts,
                    "interactionUs": interaction_us,
                    "profileScene": scene,
                    "scenarioReady": scenario_ready,
                    "lagUs": lag_us,
                    "draftUs": draft_us,
                    "publishUs": publish_us,
                    "publishQueued": publish_queued,
                })
            }) else {
                break;
            };
            lag_us.clear();
            let mut stdout = io::stdout().lock();
            if writeln!(stdout, "{report}")
                .and_then(|_| stdout.flush())
                .is_err()
            {
                break;
            }
        }
    })
    .detach();

    Some(view)
}

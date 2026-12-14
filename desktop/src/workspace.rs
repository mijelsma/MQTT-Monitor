use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    App, AppContext, Context, Entity, FocusHandle, ScrollStrategy, SharedString, Subscription,
    UniformListScrollHandle, Window,
};
use gpui_component::{
    ActiveTheme, Theme, ThemeMode,
    input::{InputEvent, InputState},
    slider::{SliderEvent, SliderState},
};
use mqtt_monitor::ConnectionState;
use tokio::sync::Notify;

use crate::charts::Dashboard;
use crate::inspector::InspectorCopy;
use crate::monitor::Monitor;
use crate::panel_motion::{Panel, PanelMotion, PanelResize, duration};
use crate::preferences::{
    Appearance, ChartSource, PreferenceStore, Preferences, PublishDraft, qos,
};
use crate::settings::{Editor, SettingsSection};
use crate::theme::Palette;

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Page {
    Monitor,
    Settings,
    Dashboard,
}

pub struct Workspace {
    pub page: Page,
    settings_origin: Page,
    pub monitor: Monitor,
    pub(crate) inactive_monitors: Vec<Option<Monitor>>,
    connection_states: Vec<ConnectionState>,
    pub panels: PanelMotion,
    pub preferences: Preferences,
    pub store: Option<PreferenceStore>,
    pub search: Entity<InputState>,
    pub settings_search: Entity<InputState>,
    pub tree_focus: FocusHandle,
    pub tree_scroll: UniformListScrollHandle,
    pub tree_cursor: Option<u32>,
    pub topic_input: Entity<InputState>,
    pub payload_input: Entity<InputState>,
    pub animation_speed: Entity<SliderState>,
    pub rate_samples: Entity<SliderState>,
    pub publish_qos: u8,
    pub publish_retained: bool,
    pub payload_bytes: bool,
    pub payload_open: bool,
    pub(crate) inspector_copy: InspectorCopy,
    pub publish_json: bool,
    pub section: SettingsSection,
    pub editor: Option<Editor>,
    pub chart_form_subscriptions: Vec<Subscription>,
    pub notice: Option<(String, bool)>,
    pub confirm_clear: bool,
    pub dragging_split: bool,
    pub panel_resize: Option<PanelResize>,
    pub confirm_delete_broker: Option<usize>,
    pub dashboard: Dashboard,
    pub focus: FocusHandle,
    pub route_started: Option<Instant>,
    monitor_refresh: Arc<Notify>,
    #[cfg(feature = "capacity-probe")]
    pub(crate) interactions: Option<crate::capacity_probe::InteractionProbe>,
    _subscriptions: Vec<Subscription>,
}

impl Workspace {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (store, preferences, notice) = match PreferenceStore::open() {
            Ok(store) => {
                let first_launch = !store.path().exists();
                match store.read() {
                    Ok(preferences) => {
                        let notice = (first_launch && store.path().exists())
                            .then(|| ("Imported compatible settings from Flutter.".into(), false));
                        (Some(store), preferences, notice)
                    }
                    Err(error) => (
                        None,
                        Preferences::default(),
                        Some((error.to_string(), true)),
                    ),
                }
            }
            Err(error) => (
                None,
                Preferences::default(),
                Some((error.to_string(), true)),
            ),
        };
        Self::from_preferences(window, cx, store, preferences, notice)
    }

    pub(crate) fn from_preferences(
        window: &mut Window,
        cx: &mut Context<Self>,
        store: Option<PreferenceStore>,
        preferences: Preferences,
        notice: Option<(String, bool)>,
    ) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search…"));
        let settings_search = cx.new(|cx| InputState::new(window, cx).placeholder("Find settings"));
        let topic = cx.new(|cx| InputState::new(window, cx).placeholder("example/topic"));
        let payload = cx.new(|cx| {
            InputState::new(window, cx)
                .code_editor("plain_text")
                .searchable(false)
                .placeholder("Hello world")
        });
        let slider = cx.new(|_| {
            SliderState::new()
                .min(0.0)
                .max(100.0)
                .step(10.0)
                .default_value(f32::from(preferences.animation_speed))
        });
        let rate_samples = cx.new(|_| {
            SliderState::new()
                .min(2.0)
                .max(50.0)
                .step(1.0)
                .default_value(f32::from(preferences.rate_samples))
        });
        let entity = cx.weak_entity();
        let subscriptions = vec![
            window.observe_window_appearance(move |window, cx| {
                let _ = entity.update(cx, |view, cx| {
                    if view.preferences.appearance == Appearance::System {
                        view.update_theme(window, cx);
                        cx.notify();
                    }
                });
            }),
            cx.subscribe(&settings_search, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
            cx.subscribe(&search, |view, input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    let query = input.read(cx).value().to_string();
                    if view.monitor.query != query {
                        view.monitor.query = query;
                        view.reset_topic_search();
                        cx.notify();
                    }
                }
            }),
            cx.subscribe(&slider, |view: &mut Self, _, event: &SliderEvent, cx| {
                let SliderEvent::Change(value) = event;
                view.preferences.animation_speed = value.start() as u8;
                view.save(cx);
            }),
            cx.subscribe(
                &rate_samples,
                |view: &mut Self, _, event: &SliderEvent, cx| {
                    let SliderEvent::Change(value) = event;
                    view.preferences.rate_samples = value.start() as u8;
                    view.monitor.detail = None;
                    view.monitor.historical = None;
                    view.refresh_monitor();
                    view.save(cx);
                },
            ),
        ];
        let focus = cx.focus_handle();
        focus.focus(window);
        let mut inactive_monitors: Vec<_> = (0..preferences.brokers.len())
            .map(|_| {
                Some(Monitor::new(
                    preferences.default_scope,
                    preferences.default_match,
                ))
            })
            .collect();
        inactive_monitors[preferences.active] = None;
        let mut view = Self {
            page: Page::Monitor,
            settings_origin: Page::Monitor,
            monitor: Monitor::new(preferences.default_scope, preferences.default_match),
            inactive_monitors,
            connection_states: vec![ConnectionState::Disconnected; preferences.brokers.len()],
            panels: PanelMotion::new(
                preferences
                    .last_panels
                    .unwrap_or(preferences.default_panels),
            ),
            payload_bytes: preferences.default_payload_bytes,
            publish_qos: preferences.default_publish_qos,
            preferences,
            store,
            search,
            settings_search,
            tree_focus: cx.focus_handle().tab_stop(true),
            tree_scroll: UniformListScrollHandle::new(),
            tree_cursor: None,
            topic_input: topic,
            payload_input: payload,
            animation_speed: slider,
            rate_samples,
            publish_retained: false,
            payload_open: true,
            inspector_copy: InspectorCopy::default(),
            publish_json: false,
            section: SettingsSection::Interface,
            editor: None,
            chart_form_subscriptions: Vec::new(),
            notice,
            confirm_clear: false,
            dragging_split: false,
            panel_resize: None,
            confirm_delete_broker: None,
            dashboard: Dashboard::default(),
            focus,
            route_started: None,
            monitor_refresh: Arc::new(Notify::new()),
            #[cfg(feature = "capacity-probe")]
            interactions: None,
            _subscriptions: subscriptions,
        };
        view.update_theme(window, cx);
        let auto_connect = std::env::var("MQTT_MONITOR_AUTO_CONNECT").as_deref() == Ok("1");
        let startup_targets = if auto_connect {
            vec![view.preferences.active]
        } else {
            match view.preferences.startup_connection {
                crate::preferences::StartupConnection::Connect => vec![view.preferences.active],
                crate::preferences::StartupConnection::Last => {
                    view.preferences.connected_brokers.clone()
                }
                crate::preferences::StartupConnection::Disconnected => Vec::new(),
            }
        };
        if (auto_connect
            || view.preferences.startup_connection != crate::preferences::StartupConnection::Last)
            && !view.preferences.connected_brokers.is_empty()
        {
            view.preferences.connected_brokers.clear();
            view.save(cx);
        }
        // Keychain can wait for an access prompt. Resolve startup passwords off the
        // UI thread, after the first window has had a chance to appear.
        let startup_profiles: Vec<_> = startup_targets
            .into_iter()
            .filter_map(|index| {
                view.preferences
                    .brokers
                    .get(index)
                    .cloned()
                    .map(|broker| (index, broker))
            })
            .collect();
        if !startup_profiles.is_empty() {
            let executor = cx.background_executor().clone();
            cx.spawn(async move |entity, cx| {
                executor.timer(Duration::from_millis(100)).await;
                for (index, broker) in startup_profiles {
                    let password_ref = broker.password_ref.clone();
                    let password = executor
                        .spawn(async move {
                            password_ref
                                .as_deref()
                                .map(crate::credentials::read)
                                .transpose()
                        })
                        .await;
                    let _ = entity.update(cx, |view, cx| {
                        view.connect_broker_ready(index, broker, password, cx);
                    });
                }
            })
            .detach();
        }
        view.start_updates(cx);
        view
    }

    fn start_updates(&self, cx: &mut Context<Self>) {
        let executor = cx.background_executor().clone();
        let refresh = self.monitor_refresh.clone();
        cx.spawn(async move |entity, cx| {
            loop {
                // Keep live updates paced. Panel, search and viewport changes
                // can wake this task, with one pending refresh while it reads.
                tokio::select! {
                    _ = executor.timer(Duration::from_millis(100)) => {}
                    _ = refresh.notified() => {}
                }
                let Ok((monitor, dashboard)) = entity.update(cx, |view, cx| {
                    let states: Vec<_> = (0..view.preferences.brokers.len())
                        .map(|index| {
                            view.broker_monitor(index)
                                .map_or(ConnectionState::Disconnected, Monitor::connection)
                        })
                        .collect();
                    if states != view.connection_states {
                        view.connection_states = states;
                        cx.notify();
                    }
                    let should_fetch_history =
                        view.page == Page::Monitor && view.panels.is_open(Panel::History);
                    (
                        view.monitor.request(
                            should_fetch_history,
                            view.topic_window(),
                            usize::from(view.preferences.rate_samples),
                        ),
                        view.dashboard.request(
                            view.page == Page::Dashboard,
                            view.monitor.session.as_ref(),
                            view.charts(),
                            Instant::now(),
                        ),
                    )
                }) else {
                    break;
                };
                if monitor.is_none() && dashboard.is_none() {
                    continue;
                }
                let results = executor
                    .spawn(async move {
                        (
                            monitor.map(|request| request.fetch()),
                            dashboard.map(|request| request.fetch()),
                        )
                    })
                    .await;
                if entity
                    .update(cx, |view, cx| {
                        let mut changed = false;
                        if let Some(result) = results.0 {
                            changed |= view.monitor.apply(result);
                        }
                        if let Some(result) = results.1 {
                            changed |= view.dashboard.apply(result, view.monitor.session.as_ref());
                        }
                        if changed {
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    pub(crate) fn refresh_monitor(&self) {
        self.monitor_refresh.notify_one();
    }

    pub fn connect(&mut self, cx: &mut Context<Self>) {
        self.connect_broker(self.preferences.active, cx);
    }

    pub(crate) fn broker_monitor(&self, index: usize) -> Option<&Monitor> {
        if index == self.preferences.active {
            Some(&self.monitor)
        } else {
            self.inactive_monitors.get(index)?.as_ref()
        }
    }

    fn broker_monitor_mut(&mut self, index: usize) -> Option<&mut Monitor> {
        if index == self.preferences.active {
            Some(&mut self.monitor)
        } else {
            self.inactive_monitors.get_mut(index)?.as_mut()
        }
    }

    pub(crate) fn connected_broker_count(&self) -> usize {
        (0..self.preferences.brokers.len())
            .filter(|&index| self.broker_monitor(index).is_some_and(Monitor::active))
            .count()
    }

    pub(crate) fn connect_broker(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(broker) = self.preferences.brokers.get(index).cloned() else {
            return;
        };
        let password = broker
            .password_ref
            .as_deref()
            .map(crate::credentials::read)
            .transpose();
        self.connect_broker_ready(index, broker, password, cx);
    }

    fn connect_broker_ready(
        &mut self,
        index: usize,
        broker: crate::preferences::Broker,
        password: anyhow::Result<Option<String>>,
        cx: &mut Context<Self>,
    ) {
        if self.preferences.brokers.get(index).is_none_or(|current| {
            current.password_ref != broker.password_ref
                || current.connection(None) != broker.connection(None)
        }) {
            return;
        }
        let result = password.and_then(|password| {
            self.broker_monitor_mut(index)
                .expect("broker monitor exists")
                .connect(broker.connection(password))
        });
        match result {
            Ok(()) => {
                if index == self.preferences.active {
                    self.inspector_copy.begin();
                    self.dashboard.reset();
                    self.tree_cursor = None;
                    self.reset_topic_scroll();
                }
                self.notice = None;
                if !self.preferences.connected_brokers.contains(&index) {
                    self.preferences.connected_brokers.push(index);
                    self.preferences.connected_brokers.sort_unstable();
                    self.save(cx);
                }
                cx.notify();
            }
            Err(error) => self.report(error.to_string(), true, cx),
        }
    }

    pub(crate) fn disconnect_broker(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(monitor) = self.broker_monitor_mut(index) else {
            return;
        };
        monitor.disconnect();
        self.preferences
            .connected_brokers
            .retain(|connected| *connected != index);
        self.save(cx);
        self.refresh_monitor();
    }

    pub fn choose_broker(&mut self, index: usize, cx: &mut Context<Self>) {
        if index == self.preferences.active || index >= self.preferences.brokers.len() {
            return;
        }
        self.inspector_copy.begin();
        let old_index = self.preferences.active;
        let next = self.inactive_monitors[index]
            .take()
            .expect("inactive broker monitor exists");
        let previous = std::mem::replace(&mut self.monitor, next);
        self.inactive_monitors[old_index] = Some(previous);
        let query = self.search.read(cx).value().to_string();
        if self.monitor.query != query {
            self.monitor.query = query;
            self.monitor.restart_outline();
        }
        self.tree_cursor = None;
        self.dashboard.reset();
        self.preferences.active = index;
        self.reset_topic_scroll();
        self.refresh_monitor();
        self.save(cx);
    }

    pub fn save(&mut self, cx: &mut Context<Self>) {
        if let Some(store) = &self.store
            && let Err(error) = store.write(&self.preferences)
        {
            self.notice = Some((format!("Could not save settings. {error:#}"), true));
        }
        cx.notify();
    }

    pub fn update_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dark = Palette::dark(self.preferences.appearance, window.appearance());
        let mode = if dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        if cx.theme().mode != mode {
            Theme::change(mode, Some(window), cx);
        }
        let palette = Palette::new(
            dark,
            self.preferences.accent_color,
            self.preferences.theme_preset,
        );
        let colors = &mut Theme::global_mut(cx).colors;
        colors.background = palette.background.into();
        colors.foreground = palette.primary.into();
        colors.popover = palette.surface.into();
        colors.popover_foreground = palette.primary.into();
        colors.border = palette.border.into();
        colors.input = palette.border.into();
        colors.muted_foreground = palette.muted.into();
        colors.muted = palette.pane.into();
        colors.secondary = palette.control.into();
        colors.secondary_foreground = palette.primary.into();
        colors.secondary_hover = palette.selected.into();
        colors.secondary_active = palette.selected.into();
        colors.accent = palette.control.into();
        colors.accent_foreground = palette.primary.into();
        colors.primary = palette.accent_fill.into();
        colors.primary_foreground = palette.on_accent.into();
        colors.primary_hover = palette.accent.into();
        colors.primary_active = palette.accent_fill.into();
        colors.ring = palette.accent.into();
        colors.slider_bar = palette.accent.into();
        colors.slider_thumb = palette.accent.into();
        colors.switch = palette.control.into();
        colors.switch_thumb = gpui::rgb(0xf6f7fa).into();
    }

    pub fn select_settings_section(
        &mut self,
        section: SettingsSection,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        self.section = section;
        self.editor = None;
        self.chart_form_subscriptions.clear();
        self.confirm_delete_broker = None;
        self.notice = None;
        if matches!(
            section,
            SettingsSection::Interface | SettingsSection::Monitoring
        ) {
            // The first frame measures the track. Draw the thumb on the next frame.
            let id = cx.entity_id();
            window.on_next_frame(move |window, _| {
                window.on_next_frame(move |_, app| app.notify(id));
            });
        }
        cx.notify();
    }

    pub fn report(&mut self, text: String, error: bool, cx: &mut Context<Self>) {
        self.notice = Some((text, error));
        cx.notify();
    }

    pub fn navigate(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        if self.page != page {
            if page == Page::Settings {
                self.settings_origin = self.page;
                self.settings_search
                    .update(cx, |input, cx| input.set_value("", window, cx));
            }
            self.page = page;
            self.notice = None;
            self.editor = None;
            self.panel_resize = None;
            self.chart_form_subscriptions.clear();
            self.confirm_clear = false;
            self.confirm_delete_broker = None;
            self.route_started = self.preferences.animations.then(Instant::now);
            self.focus.focus(window);
            cx.notify();
        }
    }

    pub fn settings_origin(&self) -> Page {
        self.settings_origin
    }

    pub fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let target = if self.page == Page::Settings {
            self.settings_origin
        } else {
            Page::Monitor
        };
        self.navigate(target, window, cx);
    }

    pub fn toggle_panel(&mut self, panel: Panel, cx: &mut Context<Self>) {
        self.show_panel(panel, !self.panels.is_open(panel), cx);
    }

    pub fn show_panel(&mut self, panel: Panel, open: bool, cx: &mut Context<Self>) {
        let changed = self.panels.is_open(panel) != open;
        self.panels.set(
            panel,
            open,
            duration(
                self.preferences.animations,
                self.preferences.animation_speed,
            ),
            Instant::now(),
        );
        if changed && let Some(last) = &mut self.preferences.last_panels {
            last[panel.index()] = open;
            self.save(cx);
        }
        if open && matches!(panel, Panel::Detail | Panel::History) {
            self.refresh_monitor();
        }
        cx.notify();
    }

    pub fn draft(&self, cx: &App) -> PublishDraft {
        PublishDraft {
            topic: self.topic_input.read(cx).value().to_string(),
            payload: self.payload_input.read(cx).value().to_string(),
            qos: self.publish_qos,
            retained: self.publish_retained,
        }
    }

    pub fn load_draft(&mut self, draft: PublishDraft, window: &mut Window, cx: &mut Context<Self>) {
        self.topic_input
            .update(cx, |state, cx| state.set_value(draft.topic, window, cx));
        self.payload_input
            .update(cx, |state, cx| state.set_value(draft.payload, window, cx));
        self.publish_qos = draft.qos;
        self.publish_retained = draft.retained;
        self.show_panel(Panel::Publish, true, cx);
    }

    pub fn set_publish_format(&mut self, json: bool, cx: &mut Context<Self>) {
        self.publish_json = json;
        self.payload_input.update(cx, |input, cx| {
            input.set_highlighter(if json { "json" } else { "plain_text" }, cx);
        });
        cx.notify();
    }

    pub fn publish(&mut self, cx: &mut Context<Self>) {
        let result = (|| {
            let session = self
                .monitor
                .session
                .as_ref()
                .filter(|_| self.monitor.connection() == ConnectionState::Connected)
                .ok_or(mqtt_monitor::MonitorError::NotConnected)?;
            let draft = self.draft(cx);
            let topic = self.preferences.interpolate(&draft.topic)?;
            let payload = self.preferences.interpolate(&draft.payload)?.into_bytes();
            if self.publish_json {
                serde_json::from_slice::<serde_json::Value>(&payload)
                    .map_err(|error| anyhow::anyhow!("Invalid JSON: {error}"))?;
            }
            session.publish(topic, payload, qos(draft.qos), draft.retained)?;
            Ok::<_, anyhow::Error>(())
        })();
        match result {
            Ok(()) => self.report(
                format!("Queued for {}", self.preferences.broker().name),
                false,
                cx,
            ),
            Err(error) => self.report(error.to_string(), true, cx),
        }
    }

    pub fn charts(&self) -> &[ChartSource] {
        self.preferences
            .charts
            .get(&self.preferences.broker().name)
            .map_or(&[], Vec::as_slice)
    }

    pub fn store_chart(&mut self, source: ChartSource, index: Option<usize>) {
        let charts = self
            .preferences
            .charts
            .entry(self.preferences.broker().name.clone())
            .or_default();
        if let Some(index) = index
            && let Some(chart) = charts.get_mut(index)
        {
            let changed = chart.topic != source.topic || chart.pointer != source.pointer;
            *chart = source;
            if changed {
                self.dashboard.source_changed(index);
            }
        } else {
            charts.push(source);
            self.dashboard.source_changed(charts.len() - 1);
        }
    }

    pub fn remove_chart(&mut self, index: usize, cx: &mut Context<Self>) {
        let broker_name = self.preferences.broker().name.clone();
        if let Some(charts) = self.preferences.charts.get_mut(&broker_name)
            && index < charts.len()
        {
            charts.remove(index);
            self.dashboard.source_removed(index);
            self.save(cx);
        }
    }

    pub fn choose_topic(
        &mut self,
        id: u32,
        route: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(row) = self.monitor.outline.iter().find(|row| row.id == id) else {
            return;
        };
        let toggle = route && row.has_children;
        self.tree_cursor = Some(id);
        self.tree_focus.focus(window);
        self.monitor.select(Some(id));
        if toggle {
            self.monitor.toggle_branch(id);
        }
        self.show_panel(Panel::Detail, true, cx);
    }

    pub fn walk_topic(
        &mut self,
        delta: usize,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rows = &self.monitor.outline;
        if rows.is_empty() {
            return;
        }
        let current = rows.iter().position(|row| Some(row.id) == self.tree_cursor);
        let index = current.map_or(if forward { 0 } else { rows.len() - 1 }, |index| {
            if forward {
                index.saturating_add(delta).min(rows.len() - 1)
            } else {
                index.saturating_sub(delta)
            }
        });
        let id = rows[index].id;
        self.choose_topic(id, false, window, cx);
        self.tree_scroll.scroll_to_item(
            index,
            if forward {
                ScrollStrategy::Bottom
            } else {
                ScrollStrategy::Top
            },
        );
    }

    pub fn step_branch(&mut self, expand: bool, window: &mut Window, cx: &mut Context<Self>) {
        let rows = &self.monitor.outline;
        let Some(index) = rows.iter().position(|row| Some(row.id) == self.tree_cursor) else {
            return;
        };
        let row = &rows[index];
        if row.has_children && row.expanded != expand {
            self.monitor.toggle_branch(row.id);
            self.refresh_monitor();
            cx.notify();
        } else if expand
            && row.expanded
            && rows
                .get(index + 1)
                .is_some_and(|next| next.depth > row.depth)
        {
            self.walk_topic(1, true, window, cx);
        } else if !expand
            && let Some(parent) = rows[..index]
                .iter()
                .rposition(|parent| parent.depth < row.depth)
        {
            self.walk_topic(index - parent, false, window, cx);
        }
    }

    pub fn find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.page == Page::Settings {
            self.settings_search
                .update(cx, |input, cx| input.focus(window, cx));
            return;
        }
        self.navigate(Page::Monitor, window, cx);
        self.search.update(cx, |input, cx| input.focus(window, cx));
    }

    pub fn new_input(
        window: &mut Window,
        cx: &mut Context<Self>,
        value: impl Into<SharedString>,
    ) -> Entity<InputState> {
        cx.new(|cx| InputState::new(window, cx).default_value(value))
    }
}

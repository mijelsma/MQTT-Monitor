use crate::i18n::tr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::component::{
    ActiveTheme, Theme, ThemeMode,
    input::{EditorState, InputEvent, InputState},
    slider::{SliderEvent, SliderState},
};
use gpui_kit::{
    App, AppContext, Context, Entity, FocusHandle, ScrollStrategy, SharedString, Subscription,
    UniformListScrollHandle, Window,
};
use mqtt_monitor::ConnectionState;
use tokio::sync::Notify;

use crate::charts::Dashboard;
use crate::inspector::{Comparison, InspectorCopy};
use crate::monitor::Monitor;
use crate::panel_motion::{Panel, PanelMotion, PanelResize, duration};
use crate::preferences::{
    Appearance, ChartSource, PreferenceStore, Preferences, PublishDraft, qos,
};
use crate::settings::{Editor, ItemLimit, SettingsSection};
use crate::theme::Palette;

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Page {
    Monitor,
    Settings,
    Dashboard,
    Traffic,
}

pub struct Workspace {
    #[cfg(any(target_os = "macos", windows))]
    pub(crate) update_state: crate::updates::State,
    pub page: Page,
    pub(crate) compact_inspector: bool,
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
    pub payload_input: Entity<EditorState>,
    pub animation_speed: Entity<SliderState>,
    pub rate_samples: Entity<SliderState>,
    pub rate_interval: Entity<SliderState>,
    pub(crate) subscription_retention: ItemLimit,
    pub(crate) open_history: ItemLimit,
    pub(crate) inline_arrays: ItemLimit,
    pub publish_qos: u8,
    pub publish_retained: bool,
    pub payload_bytes: bool,
    pub(crate) json_minified: bool,
    pub payload_open: bool,
    pub(crate) terminal: Option<crate::terminal::Terminal>,
    pub(crate) message_history_open: bool,
    pub(crate) comparison: Comparison,
    pub(crate) history_scroll: UniformListScrollHandle,
    pub(crate) inspector_copy: InspectorCopy,
    pub publish_json: bool,
    pub section: SettingsSection,
    pub editor: Option<Editor>,
    pub chart_form_subscriptions: Vec<Subscription>,
    pub notice: Option<(String, bool)>,
    pub panel_resize: Option<PanelResize>,
    pub dashboard: Dashboard,
    pub(crate) traffic: crate::traffic::Traffic,
    pub focus: FocusHandle,
    pub route_started: Option<Instant>,
    monitor_refresh: Arc<Notify>,
    startup_task: Option<gpui_kit::Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl Workspace {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (store, preferences, notice) = match PreferenceStore::open() {
            Ok(store) => {
                let first_launch = !store.path().exists();
                match store.read() {
                    Ok(preferences) => {
                        let notice = (first_launch && store.path().exists()).then(|| {
                            (
                                tr("Imported settings from a previous version.").into(),
                                false,
                            )
                        });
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
        crate::i18n::activate(preferences.language, cx);
        Self::from_preferences(window, cx, store, preferences, notice)
    }

    pub(crate) fn from_preferences(
        window: &mut Window,
        cx: &mut Context<Self>,
        store: Option<PreferenceStore>,
        preferences: Preferences,
        notice: Option<(String, bool)>,
    ) -> Self {
        let mut view = Self::build_view(window, cx, store, preferences, notice);
        let auto_connect = std::env::var("MQTT_MONITOR_AUTO_CONNECT").as_deref() == Ok("1");
        let startup_targets = if auto_connect {
            vec![view.preferences.active]
        } else {
            view.preferences.startup_targets()
        };
        // Drop only requests that will not be restored. Each successful session
        // start records its own request, including while it retries a network error.
        let previous = &mut view.preferences.connected_brokers;
        let before = previous.len();
        previous.retain(|index| startup_targets.contains(index));
        if previous.len() != before {
            view.save(cx);
        }
        // Keychain can wait for an access prompt. Resolve startup passwords off the
        // UI thread, after the first window has had a chance to appear.
        let mut startup_profiles: Vec<_> = startup_targets
            .into_iter()
            .filter_map(|index| {
                view.preferences
                    .brokers
                    .get(index)
                    .cloned()
                    .map(|broker| (index, broker))
            })
            .collect();
        // A legacy keychain prompt must not hold up the other brokers.
        startup_profiles.sort_by_key(|(_, broker)| broker.password_ref.is_some());
        if !startup_profiles.is_empty() {
            let executor = cx.background_executor().clone();
            view.startup_task = Some(cx.spawn(async move |entity, cx| {
                executor.timer(Duration::from_millis(100)).await;
                for (index, broker) in startup_profiles {
                    let (broker, password) = executor
                        .spawn(async move {
                            let password = broker.saved_password();
                            (broker, password)
                        })
                        .await;
                    let _ = entity.update(cx, |view, cx| {
                        // A manual connection or disconnect wins over a delayed startup.
                        if view
                            .broker_monitor(index)
                            .is_some_and(|m| m.session.is_none())
                        {
                            view.connect_broker_ready(index, broker, password, cx);
                        }
                    });
                }
            }));
        }
        #[cfg(any(target_os = "macos", windows))]
        if view.preferences.check_updates && !cfg!(test) {
            view.check_updates(cx);
        }
        view.start_updates(cx);
        view
    }

    fn build_view(
        window: &mut Window,
        cx: &mut Context<Self>,
        store: Option<PreferenceStore>,
        mut preferences: Preferences,
        notice: Option<(String, bool)>,
    ) -> Self {
        preferences.merge_inspector_panels();
        let [detail, _, publish, _] = preferences
            .last_panels
            .unwrap_or(preferences.default_panels);
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Search…")));
        let settings_search =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr("Find settings")));
        let topic = cx.new(|cx| InputState::new(window, cx).placeholder("example/topic"));
        let payload = cx.new(|cx| {
            EditorState::new(window, cx)
                .language("text")
                .searchable(false)
                .placeholder("…")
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
        let rate_interval = cx.new(|_| {
            SliderState::new()
                .min(500.)
                .max(5000.)
                .step(500.)
                .default_value(preferences.rate_interval_ms as f32)
        });
        let subscription_retention = ItemLimit::new(
            preferences.subscription_retention,
            mqtt_monitor::Subscription::MAX_HISTORY,
            window,
            cx,
            |view, value, cx| {
                view.preferences.subscription_retention = value;
                view.save(cx);
            },
        );
        let inline_arrays = ItemLimit::new(
            preferences.json_inline_array_max_items,
            Preferences::MAX_INLINE_ARRAY_ITEMS,
            window,
            cx,
            |view, value, cx| {
                if view.preferences.json_inline_array_max_items != value {
                    view.preferences.json_inline_array_max_items = value;
                    if let Some(terminal) = &view.terminal {
                        terminal.inline_limit_changed();
                    }
                    view.save(cx);
                }
            },
        );
        let open_history = ItemLimit::new(
            if preferences.open_topic_history == 0 {
                Preferences::DEFAULT_OPEN_TOPIC_HISTORY
            } else {
                preferences.open_topic_history
            },
            mqtt_monitor::MAX_OPEN_TOPIC_HISTORY,
            window,
            cx,
            |view, value, cx| {
                if view.preferences.open_topic_history != 0 {
                    view.set_open_history(value, cx);
                }
            },
        );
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
                let SliderEvent::Change(value) = event else {
                    return;
                };
                view.preferences.animation_speed = value.start() as u8;
                view.save(cx);
            }),
            cx.subscribe(
                &rate_interval,
                |view: &mut Self, _, event: &SliderEvent, cx| match event {
                    SliderEvent::Change(value) => {
                        view.preferences.rate_interval_ms = value.start() as u64;
                        cx.notify();
                    }
                    SliderEvent::Release(_) => view.save(cx),
                },
            ),
            cx.subscribe(
                &rate_samples,
                |view: &mut Self, _, event: &SliderEvent, cx| {
                    let SliderEvent::Change(value) = event else {
                        return;
                    };
                    view.preferences.rate_samples = value.start() as u8;
                    view.monitor.detail = None;
                    view.monitor.historical = None;
                    view.refresh_monitor();
                    view.save(cx);
                },
            ),
        ];
        let focus = cx.focus_handle();
        focus.focus(window, cx);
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
            traffic: crate::traffic::Traffic::new(preferences.traffic, window, cx),
            compact_inspector: false,
            settings_origin: Page::Monitor,
            monitor: Monitor::new(preferences.default_scope, preferences.default_match),
            inactive_monitors,
            connection_states: vec![ConnectionState::Disconnected; preferences.brokers.len()],
            #[cfg(any(target_os = "macos", windows))]
            update_state: Default::default(),
            panels: PanelMotion::new([detail, publish]),
            payload_bytes: preferences.default_payload_bytes,
            json_minified: preferences.json_minified,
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
            rate_interval,
            subscription_retention,
            open_history,
            inline_arrays,
            publish_retained: false,
            payload_open: true,
            terminal: None,
            message_history_open: false,
            comparison: Comparison::default(),
            history_scroll: UniformListScrollHandle::new(),
            inspector_copy: InspectorCopy::default(),
            publish_json: false,
            section: SettingsSection::Interface,
            editor: None,
            chart_form_subscriptions: Vec::new(),
            notice,
            panel_resize: None,
            dashboard: Dashboard::default(),
            focus,
            route_started: None,
            monitor_refresh: Arc::new(Notify::new()),
            startup_task: None,
            _subscriptions: subscriptions,
        };
        view.update_theme(window, cx);
        view
    }

    pub(crate) fn apply_import(
        &mut self,
        preferences: Preferences,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(store) = &self.store else {
            return self.report(tr("Settings storage is unavailable.").into(), true, cx);
        };
        // Finish the atomic write before changing the current session.
        if let Err(error) = store.write(&preferences) {
            return self.report(error.to_string(), true, cx);
        }
        self.monitor.disconnect();
        for monitor in self.inactive_monitors.iter().flatten() {
            monitor.disconnect();
        }
        crate::i18n::activate(preferences.language, cx);
        let mut next = Self::build_view(window, cx, self.store.take(), preferences, None);
        next.page = Page::Settings;
        next.section = SettingsSection::Advanced;
        // The existing refresh task follows this entity. Do not start a second
        // loop, reconnect brokers or interrupt an in-progress app update.
        next.monitor_refresh = self.monitor_refresh.clone();
        #[cfg(any(target_os = "macos", windows))]
        {
            next.update_state = std::mem::take(&mut self.update_state);
        }
        *self = next;
        self.report(tr("Settings imported.").into(), false, cx);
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
                let Ok((monitor, dashboard, terminal, traffic)) = entity.update(cx, |view, cx| {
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
                    let should_fetch_history = view.page == Page::Monitor
                        && view.panels.is_open(Panel::Detail)
                        && view.message_history_open;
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
                        view.terminal_request(),
                        view.traffic_request(cx),
                    )
                }) else {
                    break;
                };
                if monitor.is_none() && dashboard.is_none() && traffic.is_none() {
                    continue;
                }
                let results = executor
                    .spawn(async move {
                        (
                            monitor.map(|request| request.fetch()),
                            dashboard.map(|request| request.fetch()),
                            terminal.map(|request| request.fetch()),
                            traffic.map(|request| request.fetch()),
                        )
                    })
                    .await;
                if entity
                    .update(cx, |view, cx| {
                        let mut changed = false;
                        if let Some(result) = results.0 {
                            let before = view
                                .monitor
                                .history
                                .as_ref()
                                .and_then(|h| h.entries.first())
                                .map(|e| e.message.sequence);
                            view.monitor.rate_interval =
                                Duration::from_millis(view.preferences.rate_interval_ms);
                            changed |= view.monitor.apply(result);
                            if let Some(index) = view.monitor.take_reveal_index() {
                                view.tree_scroll
                                    .scroll_to_item(index, ScrollStrategy::Center);
                                view.refresh_monitor();
                            }
                            if view.message_history_open {
                                view.update_history_browser(before, cx);
                            }
                        }
                        if let Some(result) = results.1 {
                            changed |= view.dashboard.apply(result, view.monitor.session.as_ref());
                        }
                        if let Some(update) = results.2
                            && let Some(terminal) = &mut view.terminal
                        {
                            changed |= terminal.apply(update);
                        }
                        if let Some(result) = results.3 {
                            changed |= view.traffic_apply(result, cx);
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
        let password = broker.saved_password();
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
            current.password != broker.password
                || current.password_ref != broker.password_ref
                || current.connection(None) != broker.connection(None)
        }) {
            return;
        }
        let migration = if let (Some(store), Some(_), Ok(Some(value))) =
            (&self.store, &broker.password_ref, &password)
        {
            store.migrate_password(&mut self.preferences, index, value)
        } else {
            Ok(())
        };
        let result = password.and_then(|password| {
            self.broker_monitor_mut(index)
                .expect("broker monitor exists")
                .connect(broker.connection(password))
        });
        match result {
            Ok(()) => {
                if let Some(session) = self.broker_monitor(index).and_then(|m| m.session.as_ref()) {
                    session.set_traffic_retention(self.preferences.traffic.retention_secs);
                }
                if index == self.preferences.active {
                    self.traffic.reset();
                    self.inspector_copy.begin();
                    self.dashboard.reset();
                    self.tree_cursor = None;
                    self.reset_message_history();
                    self.reset_topic_scroll();
                }
                self.notice = None;
                if !self.preferences.connected_brokers.contains(&index) {
                    self.preferences.connected_brokers.push(index);
                    self.preferences.connected_brokers.sort_unstable();
                    self.save(cx);
                }
                if let Err(error) = migration {
                    self.report(error.to_string(), true, cx);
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
        self.compact_inspector = false;
        self.inspector_copy.begin();
        if let Some(session) = &self.monitor.session {
            session.set_open_topic(None, 0);
        }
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
        self.reset_message_history();
        self.dashboard.reset();
        self.traffic.reset();
        self.preferences.active = index;
        self.sync_open_topic();
        self.reset_topic_scroll();
        self.refresh_monitor();
        self.save(cx);
    }

    pub(crate) fn change_language(
        &mut self,
        language: crate::i18n::Language,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.preferences.language = language;
        crate::i18n::activate(language, cx);
        self.search.update(cx, |input, cx| {
            input.set_placeholder(tr("Search…"), window, cx)
        });
        self.traffic.search.update(cx, |input, cx| {
            input.set_placeholder(tr("Search topics…"), window, cx)
        });
        self.settings_search.update(cx, |input, cx| {
            input.set_placeholder(tr("Find settings"), window, cx);
            input.set_value("", window, cx);
        });
        if let Some(terminal) = &self.terminal {
            terminal.refresh_language(window, cx);
        }
        self.save(cx);
        cx.refresh_windows();
    }

    pub fn save(&mut self, cx: &mut Context<Self>) {
        if let Some(store) = &self.store
            && let Err(error) = store.write(&self.preferences)
        {
            self.notice = Some((
                crate::i18n::localized!(
                    "Could not save settings. {error:#}",
                    "Kan instellingen niet opslaan. {error:#}"
                ),
                true,
            ));
        }
        cx.notify();
    }

    pub fn update_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dark = Palette::dark(self.preferences.appearance, window.appearance());
        #[cfg(target_os = "ios")]
        gpui_platform_ios::ios::set_status_bar_style(if dark {
            gpui_platform_ios::StatusBarContentStyle::Light
        } else {
            gpui_platform_ios::StatusBarContentStyle::Dark
        });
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
        Theme::update(cx, |theme| {
            #[cfg(target_os = "ios")]
            {
                theme.font_family = "Noto Sans".into();
                theme.mono_font_family = "Fira Mono".into();
            }
            let colors = &mut theme.colors;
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
            colors.primary_hover = palette.accent_hover.into();
            colors.primary_active = palette.accent_fill.into();
            colors.button = palette.control.into();
            colors.button_hover = palette.selected.into();
            colors.button_active = palette.selected.into();
            colors.button_foreground = palette.primary.into();
            colors.button_primary = palette.accent_fill.into();
            colors.button_primary_hover = palette.accent_hover.into();
            colors.button_primary_active = palette.accent_fill.into();
            colors.button_primary_foreground = palette.on_accent.into();
            colors.button_secondary = palette.control.into();
            colors.button_secondary_hover = palette.selected.into();
            colors.button_secondary_active = palette.selected.into();
            colors.button_secondary_foreground = palette.primary.into();
            colors.list_active = palette.selected.into();
            colors.list_active_border = palette.accent.into();
            colors.list_hover = palette.control.into();
            colors.ring = palette.accent.into();
            colors.slider_bar = palette.accent.into();
            colors.slider_thumb = palette.accent.into();
            colors.switch = palette.control.into();
            colors.switch_thumb = gpui_kit::rgb(0xf6f7fa).into();
        });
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
        self.notice = None;
        if matches!(
            section,
            SettingsSection::Interface | SettingsSection::Monitoring | SettingsSection::Inspector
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
            if page == Page::Traffic {
                self.refresh_monitor();
            }
            self.page = page;
            self.notice = None;
            self.editor = None;
            self.panel_resize = None;
            self.chart_form_subscriptions.clear();
            self.route_started = self.preferences.animations.then(Instant::now);
            self.focus.focus(window, cx);
            cx.notify();
        }
    }

    pub fn settings_origin(&self) -> Page {
        self.settings_origin
    }

    pub fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.page == Page::Monitor
            && self.terminal.is_some()
            && (!Self::single_pane(window) || self.compact_inspector)
        {
            self.close_terminal(window, cx);
            return;
        }
        if self.page == Page::Monitor && Self::single_pane(window) && self.compact_inspector {
            self.compact_inspector = false;
            self.tree_focus.focus(window, cx);
            cx.notify();
            return;
        }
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
            last[panel.preference_index()] = open;
            self.save(cx);
        }
        if open && panel == Panel::Detail {
            self.refresh_monitor();
        }
        cx.notify();
    }

    pub(crate) fn set_open_history(&mut self, value: usize, cx: &mut Context<Self>) {
        if self.preferences.open_topic_history != value {
            self.preferences.open_topic_history = value;
            self.sync_open_topic();
            self.save(cx);
        }
    }

    pub(crate) fn sync_open_topic(&mut self) {
        if let Some(session) = &self.monitor.session {
            session.set_open_topic(self.monitor.selected, self.preferences.open_topic_history);
            self.monitor.history = None;
            self.refresh_monitor();
        }
    }

    pub(crate) fn reset_message_history(&mut self) {
        self.inspector_copy.hovered_level = None;
        self.json_minified = self.preferences.json_minified;
        self.terminal = None;
        self.message_history_open = false;
        self.comparison = Comparison::default();
        self.history_scroll = UniformListScrollHandle::new();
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
            input.set_highlighter(if json { "json" } else { "text" }, cx);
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
                crate::i18n::localized!(
                    "Queued for {}",
                    "In wachtrij voor {}",
                    self.preferences.broker().name
                ),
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
        if route && !toggle && Self::single_pane(window) {
            self.compact_inspector = true;
        }
        self.tree_cursor = Some(id);
        self.tree_focus.focus(window, cx);
        if self.monitor.selected != Some(id) {
            self.reset_message_history();
            self.monitor.select(Some(id));
            self.sync_open_topic();
        }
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
        if self.page == Page::Traffic {
            self.traffic
                .search
                .update(cx, |field, cx| field.focus(window, cx));
            return;
        }
        if self.page == Page::Settings {
            if !Self::single_pane(window) {
                self.settings_search
                    .update(cx, |input, cx| input.focus(window, cx));
            }
            return;
        }
        self.navigate(Page::Monitor, window, cx);
        self.compact_inspector = false;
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

#[cfg(test)]
mod kit_tests {
    use super::*;
    use gpui_kit::{TestAppContext, base::Root, component::WindowExt};

    #[gpui_kit::test]
    fn settings_import_rebuilds_the_view_only_after_saving(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        let mut workspace = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| {
                Workspace::from_preferences(
                    window,
                    cx,
                    Some(PreferenceStore::for_test(file.clone())),
                    Preferences {
                        startup_connection: crate::preferences::StartupConnection::Disconnected,
                        ..Preferences::default()
                    },
                    None,
                )
            });
            workspace = Some(view.clone());
            Root::new(view, window, cx)
        });
        let workspace = workspace.unwrap();
        cx.update(|window, cx| {
            workspace.update(cx, |view, cx| {
                let mut imported = view.preferences.clone();
                imported.brokers.push(crate::preferences::Broker {
                    name: "Studio".into(),
                    ..Default::default()
                });
                imported.default_payload_bytes = true;
                let refresh = view.monitor_refresh.clone();
                view.apply_import(imported, window, cx);
                assert!(view.page == Page::Settings && view.section == SettingsSection::Advanced);
                assert!(view.payload_bytes);
                assert!(Arc::ptr_eq(&refresh, &view.monitor_refresh));
                assert_eq!(view.connected_broker_count(), 0);
                assert!(view.broker_monitor(1).is_some());
                assert_eq!(
                    view.store.as_ref().unwrap().read().unwrap().brokers.len(),
                    2
                );

                // A directory cannot be replaced with a settings file.
                view.store = Some(PreferenceStore::for_test(dir.path().to_owned()));
                view.apply_import(Preferences::default(), window, cx);
                assert_eq!(view.preferences.brokers.len(), 2);
                assert!(view.notice.as_ref().unwrap().1);
            });
            window.draw(cx).clear(cx);
        });
    }

    #[gpui_kit::test]
    fn publish_can_save_and_load_a_shortcut_from_its_menu(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let draft = PublishDraft {
            topic: "test/shortcut".into(),
            payload: r#"{"value":42}"#.into(),
            qos: 2,
            retained: true,
        };
        let mut workspace = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let mut preferences = Preferences::default();
            preferences.startup_connection = crate::preferences::StartupConnection::Disconnected;
            preferences.last_panels = Some([false, true, false, true]);
            preferences.animations = false;
            let view =
                cx.new(|cx| Workspace::from_preferences(window, cx, None, preferences, None));
            workspace = Some(view.clone());
            Root::new(view, window, cx)
        });
        let workspace = workspace.expect("workspace initialized");
        assert!(workspace.read_with(cx, |view, _| view.panels.is_open(Panel::Publish)));
        assert!(workspace.read_with(cx, |view, _| view.panels.is_open(Panel::Detail)));
        workspace.update(cx, |view, cx| view.show_panel(Panel::Detail, false, cx));

        cx.update(|window, cx| {
            workspace.update(cx, |view, cx| view.load_draft(draft.clone(), window, cx));
            window.draw(cx).clear(cx);
        });
        let save = cx
            .debug_bounds("mqtt-save-shortcut")
            .expect("save star is visible");
        cx.simulate_click(save.center(), Default::default());
        assert!(workspace.read_with(cx, |view, _| view.preferences.shortcuts == [draft.clone()]));

        cx.update(|window, cx| {
            workspace.update(cx, |view, cx| {
                view.load_draft(PublishDraft::default(), window, cx);
            });
            window.draw(cx).clear(cx);
        });
        let menu = cx
            .debug_bounds("mqtt-publish-shortcuts")
            .expect("shortcuts menu is visible");
        cx.simulate_click(menu.center(), Default::default());
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let shortcut = cx
            .debug_bounds("mqtt-publish-shortcut-0")
            .expect("saved shortcut is in the menu");
        cx.simulate_click(shortcut.center(), Default::default());
        assert!(workspace.read_with(cx, |view, cx| view.draft(cx) == draft));
    }

    #[gpui_kit::test]
    fn workspace_preserves_drafts_and_theme_across_navigation(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let mut workspace = None;
        let window = cx.add_window(|window, cx| {
            let mut preferences = Preferences::default();
            preferences.startup_connection = crate::preferences::StartupConnection::Disconnected;
            preferences.animations = false;
            let view =
                cx.new(|cx| Workspace::from_preferences(window, cx, None, preferences, None));
            workspace = Some(view.clone());
            Root::new(view, window, cx)
        });
        let workspace = workspace.expect("workspace initialized");
        cx.update_window(window.into(), |_, window, cx| {
            workspace.update(cx, |view, cx| {
                let draft = PublishDraft {
                    topic: "test/topic".into(),
                    payload: "{\n  \"value\": 42\n}".into(),
                    qos: 1,
                    retained: true,
                };
                view.load_draft(draft.clone(), window, cx);
                view.set_publish_format(true, cx);
                view.monitor.outline = Arc::from([
                    mqtt_monitor::TopicOutlineRow {
                        id: 1,
                        depth: 0,
                        label: Arc::from("sensors"),
                        expanded: true,
                        has_children: true,
                    },
                    mqtt_monitor::TopicOutlineRow {
                        id: 2,
                        depth: 1,
                        label: Arc::from("temperature"),
                        expanded: false,
                        has_children: false,
                    },
                ]);
                view.monitor.selected = Some(2);
                view.monitor.history = Some(mqtt_monitor::HistoryPreview {
                    revision: 1,
                    visible_limit: 10,
                    entries: vec![mqtt_monitor::HistoryPreviewEntry {
                        message: mqtt_monitor::HistoryEntry {
                            sequence: 3,
                            topic_sequence: 2,
                            received_at_ms: 1_700_000_000_000,
                            payload_size: 2,
                            qos: mqtt_monitor::QoS::AtLeastOnce,
                            retained: false,
                        },
                        preview: Some("23".into()),
                        payload_available: true,
                    }],
                });
                view.message_history_open = true;
                view.show_panel(Panel::Detail, true, cx);
                assert!(view.draft(cx) == draft);
                let theme = Theme::global(cx);
                assert_eq!(theme.tokens.primary.color, theme.colors.primary);
                assert_eq!(
                    theme.tokens.button_primary.color,
                    theme.colors.button_primary
                );
            });
            window.refresh();
            window.draw(cx).clear(cx);
            workspace.update(cx, |view, cx| view.navigate(Page::Settings, window, cx));
            for section in [
                SettingsSection::Interface,
                SettingsSection::Topics,
                SettingsSection::Inspector,
                SettingsSection::Monitoring,
                SettingsSection::Brokers,
                SettingsSection::Dashboard,
                SettingsSection::Variables,
                SettingsSection::Shortcuts,
                SettingsSection::Advanced,
                SettingsSection::About,
            ] {
                workspace.update(cx, |view, cx| {
                    view.select_settings_section(section, window, cx);
                });
                window.refresh();
                window.draw(cx).clear(cx);
            }
            workspace.update(cx, |view, cx| {
                view.select_settings_section(SettingsSection::Brokers, window, cx);
                view.edit_broker(Some(0), None, window, cx);
            });
            window.refresh();
            window.draw(cx).clear(cx);
            workspace.update(cx, |view, cx| {
                view.navigate(Page::Dashboard, window, cx);
                view.edit_chart(None, None, window, cx);
            });
            window.refresh();
            window.draw(cx).clear(cx);
            assert!(window.has_active_dialog(cx));
            window.close_dialog(cx);
            workspace.update(cx, |view, cx| {
                view.cancel_settings_editor(cx);
                view.navigate(Page::Monitor, window, cx);
                assert_eq!(
                    view.payload_input.read(cx).value().as_ref(),
                    "{\n  \"value\": 42\n}"
                );
            });
            window.refresh();
            window.draw(cx).clear(cx);
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn narrow_monitor_switches_panes_without_losing_selection(cx: &mut TestAppContext) {
        use gpui_kit::{px, size};
        cx.update(gpui_kit::init);
        let mut workspace = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let mut preferences = Preferences::default();
            preferences.startup_connection = crate::preferences::StartupConnection::Disconnected;
            let view = cx.new(|cx| {
                let mut view = Workspace::from_preferences(window, cx, None, preferences, None);
                view.monitor.outline = Arc::from([mqtt_monitor::TopicOutlineRow {
                    id: 2,
                    depth: 0,
                    label: Arc::from("temperature"),
                    expanded: false,
                    has_children: false,
                }]);
                view
            });
            workspace = Some(view.clone());
            Root::new(view, window, cx)
        });
        let workspace = workspace.unwrap();
        cx.simulate_resize(size(px(375.0), px(800.0)));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let topic = cx.debug_bounds("mqtt-topic-row-2").unwrap();
        assert!(topic.size.width > px(300.0));
        cx.simulate_click(topic.center(), Default::default());
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.debug_bounds("mqtt-topic-pane").is_none());
        let back = cx.debug_bounds("mqtt-switch-pane").unwrap();
        assert!(back.right() <= px(375.0));
        cx.simulate_click(back.center(), Default::default());
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.debug_bounds("mqtt-topic-pane").is_some());
        cx.simulate_resize(size(px(1024.0), px(768.0)));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.debug_bounds("mqtt-switch-pane").is_none());
        assert_eq!(
            workspace.read_with(cx, |view, _| view.monitor.selected),
            Some(2)
        );
    }

    #[gpui_kit::test]
    fn topic_path_supports_partial_text_selection(cx: &mut TestAppContext) {
        use gpui_kit::{MouseButton, base::TextSelection, point, px};
        cx.update(gpui_kit::init);
        let mut workspace = None;
        let path = "local/ltt/airhub/airhub-0274/provision";
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| {
                let preferences = Preferences {
                    startup_connection: crate::preferences::StartupConnection::Disconnected,
                    animations: false,
                    ..Default::default()
                };
                let mut view = Workspace::from_preferences(window, cx, None, preferences, None);
                view.monitor.select(Some(1));
                view.monitor.selected_path = Some(path.to_owned());
                view
            });
            workspace = Some(view.clone());
            Root::new(view, window, cx)
        });
        let workspace = workspace.unwrap();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let bounds = cx.debug_bounds("mqtt-topic-path").unwrap();
        let click = point(bounds.left() + px(12.), bounds.top() + px(9.));
        let serial = point(bounds.left() + px(140.), click.y);
        cx.simulate_mouse_move(serial, None, Default::default());
        assert_eq!(
            workspace.read_with(cx, |v, _| v.inspector_copy.hovered_level),
            Some(17)
        );
        cx.simulate_click(serial, Default::default());
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let badge = cx.debug_bounds("topic-level-copied").unwrap();
        assert!(badge.bottom() < serial.y);
        assert_eq!(bounds, cx.debug_bounds("mqtt-topic-path").unwrap());
        cx.background_executor
            .advance_clock(Duration::from_millis(800));
        assert_eq!(
            cx.read_from_clipboard()
                .and_then(|item| item.text())
                .as_deref(),
            Some("airhub-0274")
        );
        cx.simulate_mouse_move(
            point(bounds.left(), bounds.bottom() + px(10.)),
            None,
            Default::default(),
        );
        assert_eq!(
            workspace.read_with(cx, |v, _| v.inspector_copy.hovered_level),
            None
        );
        cx.simulate_mouse_move(click, None, Default::default());
        assert_eq!(
            workspace.read_with(cx, |v, _| v.inspector_copy.hovered_level),
            Some(0)
        );
        cx.simulate_click(click, Default::default());
        assert_eq!(
            cx.read_from_clipboard()
                .and_then(|item| item.text())
                .as_deref(),
            Some("local")
        );
        cx.run_until_parked();
        cx.background_executor
            .advance_clock(Duration::from_millis(800));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.debug_bounds("topic-level-copied").is_some());
        cx.background_executor
            .advance_clock(Duration::from_millis(800));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.debug_bounds("topic-level-copied").is_none());
        let start = point(bounds.left() + px(42.), bounds.center().y);
        let end = point(bounds.left() + px(112.), bounds.center().y);
        cx.simulate_mouse_down(start, MouseButton::Left, Default::default());
        cx.simulate_mouse_move(end, Some(MouseButton::Left), Default::default());
        assert_eq!(
            workspace.read_with(cx, |v, _| v.inspector_copy.hovered_level),
            None
        );
        cx.simulate_mouse_up(end, MouseButton::Left, Default::default());
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            assert_eq!(
                cx.read_from_clipboard()
                    .and_then(|item| item.text())
                    .as_deref(),
                Some("local")
            );
            let selection = TextSelection::selected_text(window, cx);
            assert!(
                !selection.is_empty() && path.contains(&selection) && selection != path,
                "{selection:?}"
            );
        });
    }

    #[gpui_kit::test]
    #[ignore = "requires Mosquitto on 127.0.0.1:1884"]
    fn retained_label_confirm_cancel_and_skip(cx: &mut TestAppContext) {
        use gpui_kit::{VisualTestContext, point, px, size};
        use mqtt_monitor::{BrokerProfile, MonitorSession, Protocol, QoS};
        let prefix = format!("retained-ui-{}", std::process::id());
        let topics = [format!("{prefix}/one"), format!("{prefix}/two")];
        let wait = |ready: &dyn Fn() -> bool| {
            let start = Instant::now();
            while !ready() {
                assert!(start.elapsed() < Duration::from_secs(5), "broker timeout");
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        let connect = || {
            let session = MonitorSession::connect(BrokerProfile {
                host: "127.0.0.1".into(),
                port: 1884,
                protocol: Protocol::Mqtt5,
                filter: format!("{prefix}/#"),
                qos: QoS::AtLeastOnce,
            })
            .unwrap();
            wait(&|| session.connection_state() == ConnectionState::Connected);
            session
        };
        let publisher = connect();
        for path in &topics {
            publisher
                .publish(path.clone(), b"42".to_vec(), QoS::AtLeastOnce, true)
                .unwrap();
            wait(&|| publisher.traffic_topic_chain(path).is_some());
        }
        let session = connect();
        wait(&|| {
            topics
                .iter()
                .all(|p| session.traffic_topic_chain(p).is_some())
        });
        let select = |v: &mut Workspace, index: usize| {
            let id = *session
                .traffic_topic_chain(&topics[index])
                .unwrap()
                .last()
                .unwrap();
            v.monitor.select(Some(id));
            let read = v.monitor.request(false, 0..15, 5).unwrap().fetch();
            v.monitor.apply(read);
        };
        cx.update(gpui_kit::init);
        let mut workspace = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| {
                let preferences = Preferences {
                    startup_connection: crate::preferences::StartupConnection::Disconnected,
                    animations: false,
                    default_panels: [true, true, false, false],
                    ..Default::default()
                };
                let mut v = Workspace::from_preferences(window, cx, None, preferences, None);
                v.monitor.session = Some(session.clone());
                for path in &topics {
                    v.store_chart(
                        ChartSource {
                            topic: path.clone(),
                            title: path.clone(),
                            ..Default::default()
                        },
                        None,
                    );
                }
                select(&mut v, 0);
                v
            });
            workspace = Some(view.clone());
            Root::new(view, window, cx)
        });
        let workspace = workspace.unwrap();
        cx.simulate_resize(size(px(1350.), px(900.)));
        let draw = |cx: &mut VisualTestContext| cx.update(|window, cx| window.draw(cx).clear(cx));
        let click_label = |cx: &mut VisualTestContext| {
            draw(cx);
            let label = cx.debug_bounds("mqtt-remove-retained").unwrap();
            assert!(label.size.width > px(60.));
            cx.simulate_click(label.center(), Default::default());
            draw(cx);
        };
        for key in ["escape", "enter"] {
            click_label(cx);
            assert!(cx.update(|window, cx| window.has_active_dialog(cx)));
            let check = cx.debug_bounds("mqtt-skip-retained-confirmation").unwrap();
            cx.simulate_click(
                point(check.left() + px(8.), check.center().y),
                Default::default(),
            );
            draw(cx);
            cx.simulate_keystrokes(key);
            assert!(!cx.update(|window, cx| window.has_active_dialog(cx)));
            assert_eq!(
                workspace.read_with(cx, |v, _| v.preferences.confirm_clear_retained),
                key == "escape"
            );
            assert_eq!(
                session.traffic_topic_chain(&topics[0]).is_some(),
                key == "escape"
            );
            cx.background_executor
                .advance_clock(Duration::from_millis(300));
        }
        workspace.update(cx, |v, cx| {
            v.page = Page::Dashboard;
            cx.notify();
        });
        draw(cx);
        assert!(cx.debug_bounds("mqtt-dashboard-chart-0").is_none());
        assert!(cx.debug_bounds("mqtt-dashboard-chart-1").is_some());
        workspace.update(cx, |v, cx| {
            assert_eq!(v.charts().len(), 2);
            v.page = Page::Monitor;
            select(v, 1);
            cx.notify();
        });
        click_label(cx);
        assert!(!cx.update(|window, cx| window.has_active_dialog(cx)));
        assert!(session.traffic_topic_chain(&topics[1]).is_none());
        session.disconnect();
        publisher.disconnect();
    }

    #[gpui_kit::test]
    fn kit_rows_select_topics_and_history(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let mut workspace = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let mut preferences = Preferences::default();
            preferences.startup_connection = crate::preferences::StartupConnection::Disconnected;
            preferences.animations = false;
            preferences.default_panels = [true, true, false, false];
            let view = cx.new(|cx| {
                let mut view = Workspace::from_preferences(window, cx, None, preferences, None);
                view.monitor.outline = Arc::from([
                    mqtt_monitor::TopicOutlineRow {
                        id: 2,
                        depth: 0,
                        label: Arc::from("temperature"),
                        expanded: false,
                        has_children: false,
                    },
                    mqtt_monitor::TopicOutlineRow {
                        id: 3,
                        depth: 0,
                        label: Arc::from("humidity"),
                        expanded: false,
                        has_children: false,
                    },
                ]);
                view
            });
            workspace = Some(view.clone());
            Root::new(view, window, cx)
        });
        let workspace = workspace.expect("workspace initialized");
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let empty = cx
            .debug_bounds("mqtt-empty-No topic selected")
            .expect("empty inspector is visible");
        assert!(
            empty.size.width > gpui_kit::px(100.0),
            "empty inspector text needs room to wrap"
        );
        let row = cx
            .debug_bounds("mqtt-topic-row-2")
            .expect("topic is visible");
        assert!(row.size.width > gpui_kit::px(100.0));
        assert!(row.size.height > gpui_kit::px(20.0));
        cx.simulate_click(row.center(), Default::default());
        assert_eq!(
            workspace.read_with(cx, |view, _| view.monitor.selected),
            Some(2)
        );

        let next_row = cx
            .debug_bounds("mqtt-topic-row-3")
            .expect("second topic is visible");
        let comfortable_spacing = next_row.origin.y - row.origin.y;
        workspace.update(cx, |view, cx| {
            view.preferences.compact_rows = true;
            cx.notify();
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let compact_selected = cx.debug_bounds("mqtt-topic-row-2").unwrap();
        let compact_next = cx.debug_bounds("mqtt-topic-row-3").unwrap();
        let compact_spacing = compact_next.origin.y - compact_selected.origin.y;
        assert_eq!(compact_spacing, gpui_kit::px(24.0));
        assert!(comfortable_spacing - compact_spacing >= gpui_kit::px(12.0));
        assert_eq!(compact_selected.size.height, compact_next.size.height);
        assert_eq!(compact_selected.size.height, gpui_kit::px(20.0));

        workspace.update(cx, |view, _| {
            view.monitor.history = Some(mqtt_monitor::HistoryPreview {
                revision: 1,
                visible_limit: 10,
                entries: [3_u64, 2]
                    .into_iter()
                    .map(|sequence| mqtt_monitor::HistoryPreviewEntry {
                        message: mqtt_monitor::HistoryEntry {
                            sequence,
                            topic_sequence: sequence,
                            received_at_ms: 1_700_000_000_000,
                            payload_size: 2,
                            qos: mqtt_monitor::QoS::AtLeastOnce,
                            retained: false,
                        },
                        preview: Some("23".into()),
                        payload_available: true,
                    })
                    .collect(),
            });
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let history_tab = cx
            .debug_bounds("mqtt-message-history-tab")
            .expect("history tab is visible in Message Detail");
        cx.simulate_click(history_tab.center(), Default::default());
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let history = cx
            .debug_bounds("mqtt-history-message-2")
            .expect("history is visible");
        assert!(history.size.width > gpui_kit::px(100.0));
        cx.simulate_click(history.center(), Default::default());
        assert_eq!(
            workspace.read_with(cx, |view, _| view.monitor.history_sequence),
            Some(2)
        );

        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(workspace.read_with(cx, |view, _| view.message_history_open));
        cx.debug_bounds("mqtt-history-payload")
            .expect("oldest message stays readable");
        let newer = cx.debug_bounds("mqtt-history-newer").unwrap();
        cx.simulate_click(newer.center(), Default::default());
        assert_eq!(
            workspace.read_with(cx, |v, _| v.monitor.history_sequence),
            Some(3)
        );
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let pin = cx.debug_bounds("mqtt-history-pin-2").unwrap();
        cx.simulate_click(pin.center(), Default::default());
        assert_eq!(
            workspace.read_with(cx, |v, _| v.monitor.history_sequence),
            Some(3)
        );
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let message = cx.debug_bounds("mqtt-segment-Message").unwrap();
        cx.simulate_click(message.center(), Default::default());
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let latest = cx
            .debug_bounds("mqtt-show-latest-message")
            .expect("Message still opens the selected entry with a way back to live data");
        cx.simulate_click(latest.center(), Default::default());
        assert!(workspace.read_with(cx, |view, _| view.monitor.history_sequence.is_none()));
        workspace.update(cx, |view, cx| view.show_panel(Panel::Publish, true, cx));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let handle = cx
            .debug_bounds("mqtt-panel-divider-1")
            .expect("panel divider is visible");
        let before = workspace.read_with(cx, |view, _| view.panels.sample(Instant::now()).0);
        let start = handle.center();
        cx.simulate_mouse_down(start, gpui_kit::MouseButton::Left, Default::default());
        cx.simulate_mouse_move(
            start + gpui_kit::point(gpui_kit::px(0.0), gpui_kit::px(30.0)),
            gpui_kit::MouseButton::Left,
            Default::default(),
        );
        cx.simulate_mouse_up(start, gpui_kit::MouseButton::Left, Default::default());
        let after = workspace.read_with(cx, |view, _| view.panels.sample(Instant::now()).0);
        assert_ne!(before, after, "dragging the Kit handle resizes the panels");

        cx.update(|window, cx| window.draw(cx).clear(cx));
        let pane = cx
            .debug_bounds("mqtt-topic-pane")
            .expect("topic pane is visible");
        let split_start = gpui_kit::point(pane.right(), pane.center().y);
        let split_before = workspace.read_with(cx, |view, _| view.preferences.split_fraction);
        cx.simulate_mouse_down(split_start, gpui_kit::MouseButton::Left, Default::default());
        cx.simulate_mouse_move(
            split_start + gpui_kit::point(gpui_kit::px(10.0), gpui_kit::px(0.0)),
            gpui_kit::MouseButton::Left,
            Default::default(),
        );
        cx.simulate_mouse_move(
            split_start + gpui_kit::point(gpui_kit::px(40.0), gpui_kit::px(0.0)),
            gpui_kit::MouseButton::Left,
            Default::default(),
        );
        cx.simulate_mouse_up(
            split_start + gpui_kit::point(gpui_kit::px(40.0), gpui_kit::px(0.0)),
            gpui_kit::MouseButton::Left,
            Default::default(),
        );
        let split_after = workspace.read_with(cx, |view, _| view.preferences.split_fraction);
        assert_ne!(
            split_before, split_after,
            "dragging the Kit split persists its position"
        );

        cx.update(|window, cx| window.draw(cx).clear(cx));
        let json = cx
            .debug_bounds("mqtt-segment-JSON")
            .expect("publish JSON format is visible");
        cx.simulate_click(json.center(), Default::default());
        assert!(workspace.read_with(cx, |view, _| view.publish_json));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let qos = cx
            .debug_bounds("mqtt-segment-Q2")
            .expect("publish QoS is visible");
        cx.simulate_click(qos.center(), Default::default());
        assert_eq!(workspace.read_with(cx, |view, _| view.publish_qos), 2);
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let retain = cx
            .debug_bounds("mqtt-segment-Retain")
            .expect("retain control is visible");
        cx.simulate_click(retain.center(), Default::default());
        assert!(workspace.read_with(cx, |view, _| view.publish_retained));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let retain = cx.debug_bounds("mqtt-segment-Retain").unwrap();
        cx.simulate_click(retain.center(), Default::default());
        assert!(!workspace.read_with(cx, |view, _| view.publish_retained));

        cx.update(|window, cx| window.draw(cx).clear(cx));
        let clear = cx
            .debug_bounds("mqtt-clear-topics")
            .expect("clear button is visible");
        cx.simulate_click(clear.center(), Default::default());
        assert!(cx.update(|window, cx| window.has_active_dialog(cx)));
        cx.simulate_keystrokes("escape");
        assert!(!cx.update(|window, cx| window.has_active_dialog(cx)));
        assert_eq!(
            workspace.read_with(cx, |view, _| view.monitor.outline.len()),
            2
        );

        cx.update(|window, cx| {
            workspace.update(cx, |view, cx| {
                view.navigate(Page::Settings, window, cx);
                view.select_settings_section(SettingsSection::Brokers, window, cx);
            });
            window.draw(cx).clear(cx);
        });
        let broker = cx
            .debug_bounds("mqtt-broker-profile-0")
            .expect("broker row is visible");
        cx.simulate_click(broker.center(), Default::default());
        cx.update(|window, cx| window.draw(cx).clear(cx));
        for (tab, label) in [
            ("mqtt-broker-tab-0", "mqtt-broker-tab-label-0"),
            ("mqtt-broker-tab-1", "mqtt-broker-tab-label-1"),
            ("mqtt-broker-tab-2", "mqtt-broker-tab-label-2"),
        ] {
            let tab = cx.debug_bounds(tab).expect("broker tab is visible");
            let label = cx
                .debug_bounds(label)
                .expect("broker tab label is rendered");
            assert!(label.size.width > gpui_kit::px(30.0));
            assert!(label.left() >= tab.left() && label.right() <= tab.right());
            assert!(label.top() >= tab.top() && label.bottom() <= tab.bottom());
        }
        let security = cx
            .debug_bounds("mqtt-broker-tab-1")
            .expect("security tab is visible");
        cx.simulate_click(security.center(), Default::default());
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.debug_bounds("mqtt-broker-security").is_some());
        let subscriptions = cx
            .debug_bounds("mqtt-broker-tab-2")
            .expect("subscriptions tab is visible");
        cx.simulate_click(subscriptions.center(), Default::default());
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.debug_bounds("mqtt-broker-subscriptions").is_some());
        let subscription = cx
            .debug_bounds("mqtt-broker-subscription-0")
            .expect("subscription row is visible");
        cx.simulate_click(subscription.center(), Default::default());
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.debug_bounds("mqtt-broker-subscription-editor").is_some());

        cx.update(|window, cx| {
            workspace.update(cx, |view, cx| {
                view.cancel_settings_editor(cx);
                view.store_chart(ChartSource::default(), None);
                view.select_settings_section(SettingsSection::Dashboard, window, cx);
            });
            window.draw(cx).clear(cx);
        });
        let chart = cx
            .debug_bounds("mqtt-settings-chart-0")
            .expect("chart row is visible in settings");
        cx.simulate_click(chart.center(), Default::default());
        assert!(workspace.read_with(cx, |view, _| matches!(view.editor, Some(Editor::Chart(_)))));

        cx.update(|window, cx| {
            workspace.update(cx, |view, cx| {
                view.cancel_settings_editor(cx);
                view.navigate(Page::Dashboard, window, cx);
            });
            window.draw(cx).clear(cx);
        });
        let chart = cx
            .debug_bounds("mqtt-dashboard-chart-0")
            .expect("chart card is visible on the dashboard");
        cx.simulate_click(chart.center(), Default::default());
        assert!(cx.update(|window, cx| window.has_active_dialog(cx)));
        cx.simulate_keystrokes("escape");
        assert!(!cx.update(|window, cx| window.has_active_dialog(cx)));
        assert!(workspace.read_with(cx, |view, _| view.editor.is_none()));
    }
}

//! A single time window and set of filters feed all three Traffic views.
use crate::{
    i18n::tr,
    preferences::{TrafficSettings, TrafficView},
    theme::Palette,
    workspace::{Page, Workspace},
};
use gpui_kit::component::{
    IconName, Sizable,
    button::{Button, ButtonVariants},
    input::{InputEvent, InputState},
    menu::{PopupMenu, PopupMenuItem},
};
use gpui_kit::{
    AnyElement, App, Context, Entity, FontWeight, Hsla, IntoElement, Window, div, prelude::*, px,
};
use mqtt_monitor::{
    MonitorSession, TrafficPoint, TrafficQuery, TrafficRow, TrafficSnapshot, TrafficStats,
};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

mod tree;
use tree::{Branch, under};
mod detail;
mod filters;
mod flow;
mod heatmap;
mod history;
mod shell;
mod statistics;

pub(crate) fn t(en: &'static str, nl: &'static str) -> &'static str {
    if crate::i18n::dutch() { nl } else { en }
}

fn rate(value: f64) -> String {
    if value.fract().abs() < 0.005 {
        format!("{value:.0}/s")
    } else if value < 1. {
        format!("{value:.2}/s")
    } else {
        format!("{value:.1}/s")
    }
}

fn bytes(mut value: f64) -> String {
    let mut unit = "B";
    for next in ["KiB", "MiB", "GiB", "TiB"] {
        if value < 1024. {
            break;
        }
        value /= 1024.;
        unit = next;
    }
    if unit == "B" || value >= 100. {
        format!("{value:.0} {unit}")
    } else {
        format!("{value:.1} {unit}")
    }
}

fn age(now: u64, last: u64) -> String {
    if last == 0 {
        return "—".into();
    }
    let s = now.saturating_sub(last) / 1000;
    match s {
        0 => t("Now", "Nu").into(),
        1..60 => format!("{s} s"),
        60..3600 => format!("{} min", s / 60),
        _ => format!("{} h", s / 3600),
    }
}

pub(crate) struct Traffic {
    pub(crate) search: Entity<InputState>,
    inputs: [Entity<InputState>; 4],
    _subscriptions: Vec<gpui_kit::Subscription>,
    filter: TrafficQuery,
    filters_open: bool,
    depth: usize,
    view: TrafficView,
    flow: flow::FlowState,
    history: history::HistoryState,
    heatmap: heatmap::HeatmapState,
    statistics: statistics::StatisticsState,
    data: Arc<TrafficSnapshot>,
    tree: Arc<Vec<Branch>>,
    selected: Option<String>,
    drawer_ready: bool,
    focus: Option<String>,
    paused: Option<u64>,
    window_secs: u32,
    detail: Option<detail::Detail>,
    last: Option<(Instant, RequestKey)>,
    session: std::sync::Weak<MonitorSession>,
}

#[derive(Clone, PartialEq)]
struct RequestKey {
    query: TrafficQuery,
    budget: usize,
    depth: usize,
    fanout: usize,
    broker: String,
    dutch: bool,
}

pub(crate) struct Read {
    key: RequestKey,
    session: Arc<MonitorSession>,
}
pub(crate) struct ResultSet {
    request: Read,
    data: TrafficSnapshot,
    tree: Vec<Branch>,
    detail: Option<detail::Detail>,
}

impl Read {
    pub(crate) fn fetch(self) -> ResultSet {
        let k = &self.key;
        let data = self.session.traffic(&k.query);
        let mut tree = tree::project(
            &data,
            &k.broker,
            k.query.focus.as_deref(),
            k.depth,
            k.budget,
            k.fanout,
        );
        if k.dutch {
            for b in &mut tree {
                if b.other {
                    b.label = "Overig".into();
                }
            }
        }
        let detail = k
            .query
            .selected
            .as_ref()
            .and_then(|path| detail::Detail::read(path, &data, &self.session));
        ResultSet {
            request: self,
            data,
            tree,
            detail,
        }
    }
}

impl Traffic {
    pub(crate) fn new(
        p: TrafficSettings,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Search topics…")));
        let inputs = std::array::from_fn(|i| {
            cx.new(|cx| {
                let mut field = InputState::new(window, cx);
                if i > 0 {
                    field = field.validate(move |v, _| {
                        v.is_empty()
                            || if i == 3 {
                                v.parse::<u64>().is_ok()
                            } else {
                                v.replace(',', ".")
                                    .parse::<f64>()
                                    .is_ok_and(|n| n.is_finite() && n >= 0.)
                            }
                    });
                }
                field
            })
        });
        let subscriptions = std::iter::once(&search)
            .chain(&inputs)
            .map(|field| {
                cx.subscribe(field, |view, _, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        view.refresh_monitor();
                        cx.notify();
                    }
                })
            })
            .collect();
        Self {
            search,
            inputs,
            _subscriptions: subscriptions,
            filter: Default::default(),
            filters_open: false,
            view: p.view,
            depth: 4,
            window_secs: p.window_secs,
            paused: None,
            focus: None,
            selected: None,
            drawer_ready: false,
            flow: Default::default(),
            history: Default::default(),
            heatmap: Default::default(),
            statistics: Default::default(),
            data: Default::default(),
            tree: Default::default(),
            detail: None,
            last: None,
            session: Default::default(),
        }
    }

    pub(crate) fn reset(&mut self) {
        self.last = None;
        self.data = Default::default();
        self.tree = Default::default();
        self.flow = Default::default();
        self.history = Default::default();
        self.statistics = Default::default();
        self.heatmap = Default::default();
        self.selected = None;
        self.focus = None;
        self.paused = None;
        self.detail = None;
        self.filter.subscription.clear();
        self.session = Default::default();
    }

    pub(crate) fn topic_cleared(&mut self, path: &str) {
        // A paused view also needs a fresh snapshot at its original endpoint.
        self.last = None;
        self.data = Default::default();
        self.tree = Default::default();
        self.detail = None;
        let session = self.session.upgrade();
        let gone = |branch: &String| {
            under(path, branch)
                && session
                    .as_ref()
                    .is_none_or(|s| s.traffic_topic_chain(branch).is_none())
        };
        if self.selected.as_ref().is_some_and(gone) {
            self.selected = None;
        }
        if self.focus.as_ref().is_some_and(gone) {
            self.focus = None;
            self.flow = Default::default();
        }
    }

    fn key(&self, p: TrafficSettings, broker: &str, cx: &App) -> RequestKey {
        let value = |i: usize| self.inputs[i].read(cx).value().to_string();
        let query = TrafficQuery {
            search: self.search.read(cx).value().to_string(),
            exclude: value(0),
            min_rate: value(1).replace(',', ".").parse().ok(),
            max_rate: value(2).replace(',', ".").parse().ok(),
            min_size: value(3).parse().unwrap_or_default(),
            window_secs: self.window_secs.min(p.retention_secs),
            end_ms: self.paused,
            focus: self.focus.clone(),
            selected: self.selected.clone(),
            ..self.filter.clone()
        };
        RequestKey {
            query,
            budget: p.max_nodes,
            depth: self.depth,
            fanout: if self.view == TrafficView::Flow {
                10
            } else {
                p.max_nodes
            },
            broker: broker.into(),
            dutch: crate::i18n::dutch(),
        }
    }
}

impl Workspace {
    pub(crate) fn traffic_request(&mut self, cx: &App) -> Option<Read> {
        if self.page != Page::Traffic {
            return None;
        }
        let session = self.monitor.session.as_ref()?;
        let p = self.preferences.traffic;
        let state = &mut self.traffic;
        if state
            .session
            .upgrade()
            .is_none_or(|old| !Arc::ptr_eq(&old, session))
        {
            state.reset();
            state.session = Arc::downgrade(session);
        }
        let key = state.key(p, &self.preferences.broker().name, cx);
        if let Some((then, prev)) = &state.last
            && *prev == key
            && (state.paused.is_some() || then.elapsed() < Duration::from_millis(p.refresh_ms))
        {
            return None;
        }
        state.last = Some((Instant::now(), key.clone()));
        Some(Read {
            key,
            session: session.clone(),
        })
    }

    pub(crate) fn traffic_apply(&mut self, result: ResultSet, cx: &App) -> bool {
        if self.page != Page::Traffic
            || self.traffic.last.is_none()
            || !self
                .monitor
                .session
                .as_ref()
                .is_some_and(|s| Arc::ptr_eq(s, &result.request.session))
            || self.traffic.key(
                self.preferences.traffic,
                &self.preferences.broker().name,
                cx,
            ) != result.request.key
        {
            self.traffic.last = None;
            return false;
        }
        self.traffic.data = Arc::new(result.data);
        self.traffic.tree = Arc::new(result.tree);
        self.traffic.detail = result.detail;
        true
    }

    fn traffic_select(&mut self, path: String, cx: &mut Context<Self>) {
        if self.traffic.selected.as_ref() != Some(&path) {
            if self.traffic.selected.is_none() {
                // Keep the node under the pointer until the double-click can complete.
                self.traffic.drawer_ready = false;
                let timer = cx.background_executor().timer(Duration::from_millis(280));
                cx.spawn(async move |view, cx| {
                    timer.await;
                    let _ = view.update(cx, |v, cx| {
                        v.traffic.drawer_ready = true;
                        cx.notify();
                    });
                })
                .detach();
            }
            self.traffic.selected = Some(path);
            self.traffic.detail = None;
            self.refresh_monitor();
            cx.notify();
        }
    }

    fn traffic_focus(&mut self, path: Option<String>, cx: &mut Context<Self>) {
        self.traffic.focus = path;
        self.traffic.flow = Default::default();
        self.traffic.selected = None;
        self.traffic.detail = None;
        self.refresh_monitor();
        cx.notify();
    }

    fn traffic_other(&mut self, parent: Option<String>, cx: &mut Context<Self>) {
        self.traffic.view = TrafficView::Statistics;
        self.traffic_focus(parent, cx);
    }

    fn traffic_range(&mut self, paused: Option<u64>, secs: u32, cx: &mut Context<Self>) {
        self.traffic.window_secs = secs.clamp(1, self.preferences.traffic.retention_secs);
        self.traffic.paused = paused;
        self.refresh_monitor();
        cx.notify();
    }

    pub(crate) fn traffic_defaults(&mut self, old: TrafficSettings) {
        let p = self.preferences.traffic;
        if old.view != p.view {
            self.traffic.view = p.view;
        }
        if old.window_secs != p.window_secs {
            self.traffic.window_secs = p.window_secs;
        }
        self.traffic.window_secs = self.traffic.window_secs.min(p.retention_secs);
        if old.retention_secs != p.retention_secs {
            for i in 0..self.preferences.brokers.len() {
                if let Some(s) = self.broker_monitor(i).and_then(|m| m.session.as_ref()) {
                    s.set_traffic_retention(p.retention_secs);
                }
            }
            self.traffic.paused = None;
        }
        self.traffic.last = None;
    }
}

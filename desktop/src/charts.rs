use crate::i18n::tr;
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::component::{
    IconName, Sizable,
    button::Button,
    menu::{DropdownMenu, PopupMenuItem},
    plot::{
        Curve, Grid,
        shape::{Bar, Line},
    },
};
use gpui_kit::{AnyElement, Context, FontWeight, Hsla, Rgba, Window, canvas, div, prelude::*, px};
use mqtt_monitor::MonitorSession;
use serde_json::Value;

use crate::preferences::{ChartSource, ChartStyle, ChartWindow};
use crate::settings::SettingsSection;
use crate::theme::Palette;
use crate::workspace::{Page, Workspace};
use crate::workspace_view::{
    TOOLBAR_CONTROL_HEIGHT, empty, toolbar_action, window_drag_area, window_toolbar,
};

#[derive(Default)]
pub struct Dashboard {
    series: Vec<Series>,
    pub paused: bool,
    last_update: Option<Instant>,
    generation: u64,
}

#[derive(Clone, Default)]
struct Series {
    after: u64,
    points: VecDeque<(u64, Option<f64>)>,
}

pub struct ChartRequest {
    session: Arc<MonitorSession>,
    generation: u64,
    sources: Vec<ChartSource>,
    series: Vec<Series>,
    now: Instant,
}

pub struct ChartResult {
    session: Arc<MonitorSession>,
    generation: u64,
    series: Vec<Series>,
    now: Instant,
}

impl Dashboard {
    pub fn reset(&mut self) {
        self.generation += 1;
        self.series.clear();
        self.last_update = None;
    }

    pub fn source_changed(&mut self, index: usize) {
        if let Some(series) = self.series.get_mut(index) {
            *series = Series::default();
        }
        self.generation += 1;
        self.last_update = None;
    }

    pub fn source_removed(&mut self, index: usize) {
        if index < self.series.len() {
            self.series.remove(index);
        }
        self.generation += 1;
        self.last_update = None;
    }

    pub fn request(
        &self,
        visible: bool,
        session: Option<&Arc<MonitorSession>>,
        sources: &[ChartSource],
        now: Instant,
    ) -> Option<ChartRequest> {
        if !visible
            || self.paused
            || sources.is_empty()
            || self
                .last_update
                .is_some_and(|last| now.duration_since(last) < Duration::from_millis(450))
        {
            return None;
        }
        let mut series = self.series.clone();
        series.resize_with(sources.len(), Series::default);
        Some(ChartRequest {
            session: session?.clone(),
            generation: self.generation,
            sources: sources.to_vec(),
            series,
            now,
        })
    }

    pub fn apply(&mut self, result: ChartResult, session: Option<&Arc<MonitorSession>>) -> bool {
        if self.paused
            || self.generation != result.generation
            || !session.is_some_and(|s| Arc::ptr_eq(s, &result.session))
        {
            return false;
        }
        let changed = self
            .series
            .iter()
            .map(|series| series.after)
            .ne(result.series.iter().map(|series| series.after));
        self.series = result.series;
        self.last_update = Some(result.now);
        changed
    }
}

impl ChartRequest {
    pub fn fetch(mut self) -> ChartResult {
        let mut topic_samples = BTreeMap::new();
        for (source, series) in self.sources.iter().zip(&mut self.series) {
            let topic = (source.topic.as_str(), series.after);
            let samples = topic_samples.entry(topic).or_insert_with(|| {
                self.session
                    .chart_samples(source.topic.clone(), series.after)
            });
            for sample in samples {
                series.after = sample.sequence;
                let value = sample
                    .payload
                    .as_deref()
                    .and_then(|bytes| number(bytes, &source.pointer));
                series.points.push_back((sample.received_at_ms, value));
            }
            if series.points.len() > 480 {
                series.points.drain(..series.points.len() - 480);
            }
        }
        ChartResult {
            session: self.session,
            generation: self.generation,
            series: self.series,
            now: self.now,
        }
    }
}

fn number(bytes: &[u8], pointer: &str) -> Option<f64> {
    let value = if pointer.is_empty() {
        std::str::from_utf8(bytes)
            .ok()?
            .trim()
            .parse::<f64>()
            .ok()?
    } else {
        serde_json::from_slice::<Value>(bytes)
            .ok()?
            .pointer(pointer)?
            .as_f64()?
    };
    value.is_finite().then_some(value)
}

#[derive(Clone)]
pub struct NumericField {
    pub pointer: String,
    pub value: f64,
}

pub fn numeric_fields(value: Option<&Value>) -> Vec<NumericField> {
    fn visit(value: &Value, parent: &str, depth: u8, fields: &mut Vec<NumericField>) {
        if depth >= 8 || fields.len() >= 16 {
            return;
        }
        match value {
            Value::Number(number) => {
                if let Some(value) = number.as_f64() {
                    fields.push(NumericField {
                        pointer: parent.to_owned(),
                        value,
                    });
                }
            }
            Value::Object(object) => {
                for (key, value) in object {
                    let key = key.replace('~', "~0").replace('/', "~1");
                    visit(value, &format!("{parent}/{key}"), depth + 1, fields);
                    if fields.len() >= 16 {
                        break;
                    }
                }
            }
            Value::Array(values) => {
                for (index, value) in values.iter().take(24).enumerate() {
                    visit(value, &format!("{parent}/{index}"), depth + 1, fields);
                    if fields.len() >= 16 {
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    let mut fields = Vec::new();
    if let Some(value) = value {
        visit(value, "", 0, &mut fields);
    }
    fields
}

impl Workspace {
    pub(crate) fn clear_dashboard_topic(&mut self, topic: &str) {
        if let Some(charts) = self.preferences.charts.get(&self.preferences.broker().name) {
            for (index, chart) in charts.iter().enumerate() {
                if chart.topic == topic {
                    self.dashboard.source_changed(index);
                }
            }
        }
    }

    pub fn dashboard_view(
        &self,
        theme: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let sources = self.charts();
        let hidden = self
            .monitor
            .session
            .as_ref()
            .map(|session| session.cleared_topics(sources.iter().map(|s| s.topic.as_str())))
            .unwrap_or_default();
        // Keep the saved indices for editing and for looking up each live series.
        let charts: Vec<_> = sources
            .iter()
            .enumerate()
            .filter(|(_, s)| !hidden.contains(s.topic.as_str()))
            .collect();
        let columns = ((window.viewport_size().width.as_f32() - 16.0) / 252.0)
            .floor()
            .clamp(1.0, 4.0) as usize;
        let duration = self.preferences.chart_window;
        let selection = cx.entity().downgrade();
        let extent = dashboard_extent(&self.dashboard.series, duration);
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .min_h_0()
            .child(
                window_toolbar("dashboard-toolbar", theme)
                    .gap_2()
                    .content(
                        toolbar_action(
                            "dashboard-back",
                            IconName::ArrowLeft,
                            tr("Back to Monitor"),
                        )
                        .text_color(theme.accent)
                        .on_click(cx.listener(|view, _, window, cx| view.go_back(window, cx))),
                    )
                    .content(window_drag_area("dashboard-window-drag").flex_1())
                    .when(!Self::single_pane(window), |bar| {
                        bar.content(
                            theme
                                .surface()
                                .h(px(TOOLBAR_CONTROL_HEIGHT))
                                .rounded(px(8.0))
                                .px_2()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(
                                    div()
                                        .size(px(22.0))
                                        .rounded(px(5.0))
                                        .bg(Hsla::from(theme.accent).opacity(0.17))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(
                                            theme
                                                .icon(IconName::ChartPie, theme.accent)
                                                .size(px(15.0)),
                                        ),
                                )
                                .child(
                                    div()
                                        .max_w(px(112.0))
                                        .truncate()
                                        .text_size(px(12.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .child(self.preferences.broker().name.clone()),
                                ),
                        )
                    })
                    .content(
                        Button::new("dashboard-window")
                            .small()
                            .h(px(TOOLBAR_CONTROL_HEIGHT))
                            .rounded(px(8.0))
                            .outline()
                            .icon(IconName::ChevronDown)
                            .label(duration.label())
                            .tooltip(tr("Dashboard time window"))
                            .dropdown_menu(move |mut menu, _, _| {
                                for range in ChartWindow::ALL {
                                    let selection = selection.clone();
                                    menu = menu.item(
                                        PopupMenuItem::new(range.label())
                                            .checked(range == duration)
                                            .on_click(move |_, _, cx| {
                                                let _ = selection.update(cx, |view, cx| {
                                                    view.preferences.chart_window = range;
                                                    view.save(cx);
                                                });
                                            }),
                                    );
                                }
                                menu
                            }),
                    )
                    .when(!charts.is_empty(), |bar| {
                        bar.content(
                            Button::new("dashboard-pause")
                                .small()
                                .h(px(TOOLBAR_CONTROL_HEIGHT))
                                .rounded(px(8.0))
                                .outline()
                                .label(if self.dashboard.paused {
                                    tr("Resume")
                                } else {
                                    tr("Pause")
                                })
                                .on_click(cx.listener(|view, _, _, cx| {
                                    view.dashboard.paused = !view.dashboard.paused;
                                    cx.notify();
                                })),
                        )
                        .content(
                            toolbar_action("dashboard-add", IconName::Plus, tr("Add chart"))
                                .on_click(cx.listener(|view, _, window, cx| {
                                    view.edit_chart(None, None, window, cx)
                                })),
                        )
                    })
                    .content(
                        toolbar_action(
                            "dashboard-settings",
                            IconName::Settings2,
                            tr("Dashboard settings"),
                        )
                        .on_click(cx.listener(|view, _, window, cx| {
                            view.section = SettingsSection::Dashboard;
                            view.navigate(Page::Settings, window, cx);
                        })),
                    ),
            )
            .child(if charts.is_empty() {
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .items_center()
                    .gap_3()
                    .child(empty(
                        theme,
                        IconName::ChartPie,
                        if sources.is_empty() {tr("No graphs yet")} else {tr("No active graphs")},
                        if sources.is_empty() {tr("Pin a numeric value from the topic viewer to start tracking it here.")}
                        else {tr("Graphs for cleared topics reappear when new data arrives.")},
                    ))
                    .child(self.add_chart_button("dashboard-empty-add", cx))
                    .into_any_element()
            } else {
                div()
                    .id("dashboard-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(div().p_2().flex().flex_col().gap_2().children(
                        charts.chunks(columns).map(|sources| {
                            div()
                                .w_full()
                                .flex()
                                .gap_2()
                                .children(sources.iter().map(|&(index, source)| {
                                    self.dashboard_card(theme, source, index, extent, cx)
                                }))
                                .children(
                                    (sources.len()..columns).map(|_| div().min_w_0().flex_1()),
                                )
                        }),
                    ))
                    .into_any_element()
            })
            .into_any_element()
    }

    fn add_chart_button(&self, id: &'static str, cx: &mut Context<Self>) -> Button {
        Button::new(id)
            .small()
            .outline()
            .icon(IconName::Plus)
            .label(tr("Add Graph"))
            .on_click(cx.listener(|view, _, window, cx| view.edit_chart(None, None, window, cx)))
    }

    fn dashboard_card(
        &self,
        theme: Palette,
        source: &ChartSource,
        index: usize,
        extent: TimeExtent,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let data = self
            .dashboard
            .series
            .get(index)
            .map(|series| {
                series
                    .points
                    .iter()
                    .filter(|(time, _)| *time >= extent.start)
                    .copied()
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let latest = data.iter().rev().find_map(|(_, value)| *value);
        let editing = source.clone();
        let colors = [theme.accent, theme.success, theme.amber, theme.error];
        let color = colors[index % colors.len()];
        let number = latest.map_or_else(|| "—".into(), format_number);
        let seconds = extent.end.saturating_sub(extent.start).div_ceil(1000);
        let time_start = if seconds == 1 {
            tr("1 second ago").into()
        } else {
            crate::i18n::localized!("{seconds} seconds ago", "{seconds} seconden geleden")
        };
        let graph = if latest.is_some() {
            let limits = value_extent(&data, source.style);
            div()
                .w_full()
                .flex()
                .items_center()
                .gap_1()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .justify_between()
                        .h(px(112.0))
                        .text_color(theme.muted)
                        .text_size(px(9.0))
                        .child(format_number(limits.1))
                        .child(format_number(limits.0)),
                )
                .child(plot(data, theme, color, source.style, extent, limits).flex_1())
                .into_any_element()
        } else {
            div()
                .h(px(112.0))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(11.0))
                .text_color(theme.muted)
                .child(tr("Waiting for numeric messages"))
                .into_any_element()
        };
        theme
            .edit_target(
                ("dashboard-chart", index),
                crate::i18n::localized!("Edit {}", "{} bewerken", source.title),
            )
            .debug_selector(|| format!("mqtt-dashboard-chart-{index}"))
            .rounded(px(11.0))
            .bg(theme.surface)
            .border_1()
            .border_color(theme.border)
            .p_2()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .items_stretch()
            .gap_2()
            .on_click(cx.listener(move |view, _, window, cx| {
                view.edit_chart(Some(index), Some(editing.clone()), window, cx);
            }))
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().size(px(7.0)).rounded_full().bg(color))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(source.title.clone()),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap_1()
                                    .items_center()
                                    .text_color(theme.secondary)
                                    .text_size(px(11.5))
                                    .child(number)
                                    .when(!source.unit.is_empty(), |value| {
                                        value.child(source.unit.clone())
                                    }),
                            ),
                    ),
            )
            .child(graph)
            .when(latest.is_some(), |card| {
                card.child(
                    div()
                        .flex()
                        .justify_between()
                        .text_color(theme.muted)
                        .text_size(px(9.0))
                        .child(time_start)
                        .child(tr("Latest sample")),
                )
            })
            .into_any_element()
    }
}

#[derive(Clone, Copy)]
struct TimeExtent {
    start: u64,
    end: u64,
}

fn dashboard_extent(series: &[Series], window: ChartWindow) -> TimeExtent {
    let end = series
        .iter()
        .filter_map(|line| line.points.back().map(|(time, _)| *time))
        .max()
        .unwrap_or_default();
    let cutoff = end.saturating_sub(window.millis());
    let start = if window == ChartWindow::Auto {
        series
            .iter()
            .filter_map(|series| {
                series
                    .points
                    .iter()
                    .find(|(time, _)| *time >= cutoff)
                    .map(|(time, _)| *time)
            })
            .min()
            .unwrap_or(cutoff)
    } else {
        cutoff
    };
    TimeExtent { start, end }
}

fn format_number(value: f64) -> String {
    if value.abs() >= 1e6 || (value != 0.0 && value.abs() < 0.001) {
        format!("{value:.2e}")
    } else {
        format!("{value:.2}")
    }
}

fn value_extent(data: &[(u64, Option<f64>)], style: ChartStyle) -> (f64, f64) {
    let (mut minimum, mut maximum) = data
        .iter()
        .filter_map(|(_, value)| *value)
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), value| {
            (low.min(value), high.max(value))
        });
    if style == ChartStyle::Bars {
        minimum = minimum.min(0.0);
        maximum = maximum.max(0.0);
    }
    let padding = maximum * 0.08 - minimum * 0.08;
    let padding = if padding == 0.0 {
        minimum.abs().mul_add(0.02, 0.01)
    } else {
        padding
    };
    (
        (minimum - padding).max(-f64::MAX),
        (maximum + padding).min(f64::MAX),
    )
}

fn plot(
    data: Vec<(u64, Option<f64>)>,
    theme: Palette,
    color: Rgba,
    style: ChartStyle,
    extent: TimeExtent,
    (minimum, maximum): (f64, f64),
) -> impl gpui_kit::Styled + IntoElement {
    canvas(
        |bounds, _, _| bounds,
        move |_, bounds, window, cx| {
            let duration = extent.end.saturating_sub(extent.start).max(1);
            let scale = minimum.abs().max(maximum.abs()).max(1.0);
            let low = minimum / scale;
            let range = (maximum / scale - low).max(f64::EPSILON);
            let width = (bounds.size.width.as_f32() - 12.0).max(1.0);
            let height = (bounds.size.height.as_f32() - 12.0).max(1.0);
            let y_value =
                move |value: f64| 6.0 + height * (1.0 - (value / scale - low) / range) as f32;
            let points: Vec<_> = data
                .iter()
                .map(|(time, value)| {
                    value.map(|value| {
                        let x = if extent.start == extent.end {
                            width * 0.5
                        } else {
                            width * time.saturating_sub(extent.start) as f32 / duration as f32
                        };
                        (6.0 + x, y_value(value))
                    })
                })
                .collect();
            Grid::new()
                .y((0..=4).map(|tick| px(6.0 + height * tick as f32 / 4.0)))
                .stroke(theme.border)
                .paint(&bounds, window);
            if style == ChartStyle::Bars {
                Bar::new()
                    .data(points.into_iter().flatten())
                    .cross(|point: &(f32, f32)| Some(point.0 - 2.0))
                    .band_width(4.0)
                    .base(move |_| y_value(0.0))
                    .value(|point| Some(point.1))
                    .fill(move |_, _, _| color)
                    .paint(&bounds, window, cx);
            } else {
                // Missing samples split the series; do not draw across gaps.
                for segment in points.split(Option::is_none) {
                    let mut line: Vec<_> = segment.iter().flatten().copied().collect();
                    if let [point] = line.as_slice() {
                        line.push((point.0 + 0.6, point.1));
                    }
                    Line::new()
                        .data(line)
                        .x(|point: &(f32, f32)| Some(point.0))
                        .y(|point| Some(point.1))
                        .curve(Curve::Linear)
                        .stroke(color)
                        .stroke_width(px(1.8))
                        .paint(&bounds, window);
                }
            }
        },
    )
    .h(px(112.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct PlotFixture;

    impl gpui_kit::Render for PlotFixture {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let palette = Palette::new(true, 0x4c8fff, crate::preferences::ThemePreset::Graphite);
            let data = vec![(100, Some(-2.0)), (200, None), (400, Some(4.0))];
            let extent = TimeExtent { start: 0, end: 500 };
            div()
                .size_full()
                .flex()
                .flex_col()
                .children([ChartStyle::Line, ChartStyle::Bars].map(|style| {
                    plot(
                        data.clone(),
                        palette,
                        palette.accent,
                        style,
                        extent,
                        (-3.0, 5.0),
                    )
                }))
        }
    }

    #[gpui_kit::test]
    fn kit_plots_render_lines_bars_and_missing_values(cx: &mut gpui_kit::TestAppContext) {
        cx.update(gpui_kit::init);
        let (_, cx) = cx.add_window_view(|_, _| PlotFixture);
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }

    #[test]
    fn suggests_nested_numbers_and_escapes_json_pointers() {
        let payload = br#"{"device":{"a/b~c":[false,23.5]},"status":"on"}"#;
        let json = serde_json::from_slice(payload).unwrap();
        let fields = numeric_fields(Some(&json));
        assert_eq!(fields.len(), 1);
        assert_eq!(fields[0].pointer, "/device/a~1b~0c/1");
        assert_eq!(number(payload, &fields[0].pointer), Some(23.5));
    }

    #[test]
    fn time_windows_share_a_domain_and_fit_recent_data() {
        let source = Series {
            after: 4,
            points: [
                (10_000, Some(1.0)),
                (310_000, Some(3.0)),
                (312_000, Some(4.0)),
            ]
            .into(),
        };
        let auto = dashboard_extent(std::slice::from_ref(&source), ChartWindow::Auto);
        let minute = dashboard_extent(&[source], ChartWindow::Minute);
        assert_eq!((auto.start, auto.end), (310_000, 312_000));
        assert_eq!((minute.start, minute.end), (252_000, 312_000));
    }
}

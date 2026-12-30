//! The graph and the rest of Traffic always use one time domain.
use super::*;
use chrono::{DateTime, Local};
use gpui_kit::{
    CursorStyle, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Rgba, canvas,
    component::{
        Disableable,
        menu::{DropdownMenu, PopupMenuItem},
        plot::{
            Curve, Grid,
            shape::{Area, Line},
        },
    },
    relative,
};
use std::{cell::Cell, rc::Rc};

#[derive(Default)]
pub(super) struct HistoryState {
    metric: Metric,
    collapsed: bool,
    pub(super) compact_expanded: bool,
    hover: Option<f32>,
    // Keep the domain and data under the pointer fixed while the live feed advances.
    drag: Option<(f32, Arc<TrafficSnapshot>)>,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Metric {
    #[default]
    Rate,
    Bytes,
    Active,
    Average,
}

impl Metric {
    fn label(self) -> &'static str {
        match self {
            Self::Rate => t("Messages/s", "Berichten/s"),
            Self::Bytes => "Payload/s",
            Self::Active => t("Active topics", "Actieve topics"),
            Self::Average => t("Average size", "Gemiddelde grootte"),
        }
    }

    fn value(self, p: &TrafficPoint) -> f64 {
        match self {
            Self::Rate => p.rate,
            Self::Bytes => p.throughput,
            Self::Active => p.active as f64,
            Self::Average => p.average,
        }
    }

    fn format(self, x: f64) -> String {
        match self {
            Self::Rate => rate(x),
            Self::Bytes => format!("{}/s", bytes(x)),
            Self::Active => format!("{x:.0}"),
            Self::Average => bytes(x),
        }
    }
}

fn clock(ms: u64) -> String {
    DateTime::from_timestamp_millis(ms as i64)
        .map(|date| date.with_timezone(&Local).format("%H:%M:%S").to_string())
        .unwrap_or_default()
}

fn time(data: &TrafficSnapshot, x: f32) -> u64 {
    data.start_ms
        + (data.end_ms.saturating_sub(data.start_ms) as f64 * x.clamp(0., 1.) as f64).round() as u64
}

// A snapshot contains bucket starts. At the right edge, show the final bucket.
fn sample(points: &[TrafficPoint], ms: u64) -> Option<&TrafficPoint> {
    points
        .partition_point(|p| p.time_ms <= ms)
        .checked_sub(1)
        .map(|i| &points[i])
}

fn selection(data: &TrafficSnapshot, a: f32, b: f32) -> Option<(u64, u32)> {
    let start = time(data, a.min(b));
    let end = time(data, a.max(b));
    let span = end.saturating_sub(start);
    (span >= 1000).then(|| (end, span.div_ceil(1000) as u32))
}

fn duration(secs: u32) -> String {
    if secs.is_multiple_of(3600) && secs > 0 {
        format!("{}h", secs / 3600)
    } else if secs.is_multiple_of(60) && secs > 0 {
        format!("{}m", secs / 60)
    } else {
        format!("{secs}s")
    }
}

fn comparison_color(theme: Palette) -> Rgba {
    let distance = |color: Rgba| {
        let c = theme.accent;
        (c.r - color.r).powi(2) + (c.g - color.g).powi(2) + (c.b - color.b).powi(2)
    };
    if distance(theme.success) > distance(theme.amber) {
        theme.success
    } else {
        theme.amber
    }
}

impl Workspace {
    pub(super) fn traffic_history(
        &self,
        theme: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let history = &self.traffic.history;
        let metric = history.metric;
        let compact = window.viewport_size().height < px(520.);
        let collapsed = if compact {
            !history.compact_expanded
        } else {
            history.collapsed
        };
        let secs = self.traffic.window_secs;
        let retention = self.preferences.traffic.retention_secs;
        let narrow = window.viewport_size().width.as_f32() < 810.;
        let ranges = [30u32, 60, 300, 900, 1800, 3600]
            .into_iter()
            .filter(move |s| *s <= retention);
        let entity = cx.entity().downgrade();
        let data = history
            .drag
            .as_ref()
            .map(|(_, data)| data)
            .unwrap_or(&self.traffic.data);
        let compare = comparison_color(theme);
        let oldest_end = (Local::now().timestamp_millis().max(0) as u64)
            .saturating_sub(u64::from(retention.saturating_sub(secs)) * 1000);
        let previous = data.start_ms.saturating_sub(1).max(oldest_end);
        let marker = |color, name: &'static str| {
            div()
                .flex()
                .gap_1()
                .items_center()
                .child(div().rounded_full().size(px(6.)).bg(color))
                .child(name)
        };
        let controls = div()
            .flex()
            .items_center()
            .h(px(36.))
            .gap_1()
            .px_2()
            .child(
                Button::new("traffic-collapse-history")
                    .debug_selector(|| "traffic-collapse-history".into())
                    .small()
                    .ghost()
                    .icon(if collapsed {
                        IconName::ChevronRight
                    } else {
                        IconName::ChevronDown
                    })
                    .tooltip(t("Toggle chart", "Grafiek in- of uitklappen"))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if compact {
                            view.traffic.history.compact_expanded = collapsed;
                        } else {
                            view.traffic.history.collapsed = !collapsed;
                        }
                        view.traffic.history.hover = None;
                        view.traffic.history.drag = None;
                        cx.notify();
                    })),
            )
            .child(
                Button::new("traffic-metric")
                    .small()
                    .ghost()
                    .child(metric.label())
                    .child(theme.icon(IconName::ChevronDown, theme.muted).size(px(12.)))
                    .dropdown_menu(move |mut menu, _, _| {
                        for choice in [Metric::Rate, Metric::Bytes, Metric::Active, Metric::Average]
                        {
                            let entity = entity.clone();
                            menu = menu.item(
                                PopupMenuItem::new(choice.label())
                                    .checked(metric == choice)
                                    .on_click(move |_, _, cx| {
                                        let _ = entity.update(cx, |view, cx| {
                                            view.traffic.history.metric = choice;
                                            cx.notify();
                                        });
                                    }),
                            );
                        }
                        menu
                    }),
            )
            .when(
                !data.selected_series.is_empty() && window.viewport_size().width > px(550.),
                |d| {
                    d.child(
                        div()
                            .flex()
                            .gap_3()
                            .ml_2()
                            .items_center()
                            .text_color(theme.secondary)
                            .text_size(px(11.))
                            .child(marker(theme.accent, t("Total", "Totaal")))
                            .child(marker(compare, t("Selection", "Selectie"))),
                    )
                },
            )
            .when(
                !collapsed
                    && data.selected_series.is_empty()
                    && window.viewport_size().width > px(930.)
                    && data.end_ms > 0,
                |d| {
                    d.child(
                        div()
                            .ml_2()
                            .text_color(theme.muted)
                            .text_size(px(11.))
                            .child(t(
                                "Drag to select a time range",
                                "Sleep om een periode te kiezen",
                            )),
                    )
                },
            )
            .child(div().flex_1())
            .child(
                Button::new("traffic-time-previous")
                    .small()
                    .ghost()
                    .icon(IconName::ChevronLeft)
                    .tooltip(t("Previous window", "Vorige periode"))
                    .disabled(previous >= data.end_ms)
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.traffic_range(Some(previous), secs, cx);
                    })),
            )
            .map(|d| {
                if narrow {
                    let owner = cx.entity().downgrade();
                    d.child(
                        Button::new("traffic-window")
                            .small()
                            .outline()
                            .label(duration(secs))
                            .icon(IconName::ChevronDown)
                            .dropdown_menu(move |mut menu, _, _| {
                                for choice in ranges.clone() {
                                    let owner = owner.clone();
                                    menu = menu.item(
                                        PopupMenuItem::new(duration(choice))
                                            .checked(secs == choice)
                                            .on_click(move |_, _, cx| {
                                                let _ = owner.update(cx, |view, cx| {
                                                    view.traffic_range(
                                                        view.traffic.paused,
                                                        choice,
                                                        cx,
                                                    )
                                                });
                                            }),
                                    );
                                }
                                menu
                            }),
                    )
                } else {
                    d.when(!ranges.clone().any(|s| s == secs), |d| {
                        d.child(
                            div()
                                .text_color(theme.accent)
                                .text_size(px(11.))
                                .child(duration(secs)),
                        )
                    })
                    .children(ranges.map(|s| {
                        Button::new(("traffic-range", s as usize))
                            .small()
                            .ghost()
                            .rounded(px(6.))
                            .label(duration(s))
                            .bg(if s == secs {
                                theme.selected
                            } else {
                                theme.pane
                            })
                            .text_color(if s == secs {
                                theme.accent
                            } else {
                                theme.secondary
                            })
                            .on_click(cx.listener(move |view, _, _, cx| {
                                view.traffic_range(view.traffic.paused, s, cx)
                            }))
                    }))
                }
            })
            .child(
                Button::new("traffic-time-next")
                    .small()
                    .ghost()
                    .icon(IconName::ChevronRight)
                    .tooltip(t("Next window", "Volgende periode"))
                    .disabled(self.traffic.paused.is_none())
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if let Some(end) = view.traffic.paused {
                            let next = end.saturating_add(u64::from(secs) * 1000);
                            let now = Local::now().timestamp_millis().max(0) as u64;
                            view.traffic_range((next < now).then_some(next), secs, cx);
                        }
                    })),
            );
        div()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .bg(theme.pane)
            .border_t_1()
            .border_color(theme.border)
            .child(controls)
            .when(!collapsed && data.end_ms > data.start_ms, |d| {
                let height = (window.viewport_size().height.as_f32() * 0.13).clamp(58., 130.);
                let high = data
                    .series
                    .iter()
                    .chain(&data.selected_series)
                    .map(|p| metric.value(p))
                    .fold(0., f64::max);
                let top = if high > 0. { high } else { 1. };
                d.child(
                    div()
                        .flex()
                        .px_3()
                        .gap_2()
                        .text_size(px(10.))
                        .line_height(px(13.))
                        .text_color(theme.muted)
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .h(px(height))
                                .items_end()
                                .justify_between()
                                .child(metric.format(top))
                                .child("0"),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .pb_1p5()
                                .child(self.traffic_plot(data, theme, top, height, cx))
                                .child(
                                    div()
                                        .flex()
                                        .justify_between()
                                        .mt_1()
                                        .children([0., 0.5, 1.].map(|x| clock(time(data, x)))),
                                ),
                        ),
                )
            })
            .into_any_element()
    }

    fn traffic_plot(
        &self,
        data: &Arc<TrafficSnapshot>,
        theme: Palette,
        top: f64,
        height: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let history = &self.traffic.history;
        let metric = history.metric;
        let compare = comparison_color(theme);
        let extent = Rc::new(Cell::new((0.0, 1.0)));
        let position = |pos: &Rc<Cell<(f32, f32)>>| {
            let pos = pos.clone();
            move |x: f32| {
                let (left, width) = pos.get();
                ((x - left) / width).clamp(0., 1.)
            }
        };
        let down = position(&extent);
        let track = position(&extent);
        let up = position(&extent);
        let width = extent.clone();
        let plotted = data.clone();
        let chart = canvas(
            move |bounds, _, _| {
                extent.set((bounds.origin.x.as_f32(), bounds.size.width.as_f32().max(1.)));
                bounds
            },
            move |_, bounds, window, _| {
                let width = bounds.size.width.as_f32();
                let h = bounds.size.height.as_f32() - 2.;
                Grid::new()
                    .y([1., 1. + h / 2., 1. + h].map(px))
                    .stroke(theme.border)
                    .paint(&bounds, window);
                let span = plotted.end_ms.saturating_sub(plotted.start_ms).max(1);
                for (points, color, shade) in [
                    (&plotted.series, theme.accent, true),
                    (&plotted.selected_series, compare, false),
                ] {
                    if points.is_empty() {
                        continue;
                    }
                    let mut line: Vec<_> = points
                        .iter()
                        .map(|p| {
                            let x = width
                                * (p.time_ms.saturating_sub(plotted.start_ms).min(span) as f32
                                    / span as f32);
                            let y = 1. + h * (1. - (metric.value(p) / top) as f32);
                            (x, y)
                        })
                        .collect();
                    if let Some(&(_, y)) = line.last() {
                        line.push((width, y));
                    }
                    if shade {
                        Area::new()
                            .data(line.iter().copied())
                            .x(|p: &(f32, f32)| Some(p.0))
                            .y1(|p| Some(p.1))
                            .y0(h + 1.)
                            .curve(Curve::Linear)
                            .fill(Hsla::from(color).opacity(0.10))
                            .paint(&bounds, window);
                    }
                    Line::new()
                        .data(line)
                        .x(|p: &(f32, f32)| Some(p.0))
                        .y(|p| Some(p.1))
                        .curve(Curve::Linear)
                        .stroke(color)
                        .stroke_width(px(1.75))
                        .paint(&bounds, window);
                }
            },
        )
        .size_full();
        let frozen = data.clone();
        div()
            .id("traffic-time-plot")
            .debug_selector(|| "traffic-time-plot".into())
            .relative()
            .h(px(height))
            .overflow_hidden()
            .cursor(CursorStyle::Crosshair)
            .child(chart)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, e: &MouseDownEvent, _, cx| {
                    let x = down(e.position.x.as_f32());
                    view.traffic.history.drag = Some((x, frozen.clone()));
                    view.traffic.history.hover = Some(x);
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(move |view, e: &MouseMoveEvent, _, cx| {
                view.traffic.history.hover = Some(track(e.position.x.as_f32()));
                cx.notify();
            }))
            .on_hover(cx.listener(|view, over: &bool, _, cx| {
                if !over {
                    view.traffic.history.hover = None;
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |view, e: &MouseUpEvent, _, cx| {
                    if let Some((origin, held)) = view.traffic.history.drag.take() {
                        let x = up(e.position.x.as_f32());
                        if (x - origin).abs() * width.get().1 >= 3.
                            && let Some((end, period)) = selection(&held, origin, x)
                        {
                            view.traffic_range(Some(end), period, cx);
                        }
                        cx.notify();
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|view, _, _, cx| {
                    if view.traffic.history.drag.take().is_some() {
                        cx.notify();
                    }
                }),
            )
            .when_some(history.hover, |body, x| {
                let ms = time(data, x);
                let row = |label: &'static str, p: &TrafficPoint, color: Rgba| {
                    div().flex().justify_between().gap_2().child(label).child(
                        div()
                            .text_color(color)
                            .child(metric.format(metric.value(p))),
                    )
                };
                body.when_some(history.drag.as_ref(), |d, (origin, _)| {
                    d.child(
                        div()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .left(relative(x.min(*origin)))
                            .w(relative((x - *origin).abs()))
                            .bg(Hsla::from(theme.accent).opacity(0.16)),
                    )
                })
                .child(
                    div()
                        .absolute()
                        .left(relative(x))
                        .w(px(1.))
                        .h_full()
                        .bg(theme.secondary),
                )
                .child(
                    div()
                        .absolute()
                        .top(px(2.))
                        .rounded(px(6.))
                        .border_1()
                        .border_color(theme.border)
                        .px_2()
                        .py_1()
                        .text_size(px(11.))
                        .line_height(px(13.))
                        .bg(theme.surface)
                        .min_w(px(130.))
                        .text_color(theme.secondary)
                        .when(x > 0.5, |d| d.right(relative(1. - x)).mr_2())
                        .when(x <= 0.5, |d| d.left(relative(x)).ml_2())
                        .child(div().text_color(theme.primary).child(clock(ms)))
                        .when_some(sample(&data.series, ms), |d, p| {
                            d.child(row(t("Total", "Totaal"), p, theme.accent))
                        })
                        .when_some(sample(&data.selected_series, ms), |d, p| {
                            d.child(row(t("Selection", "Selectie"), p, compare))
                        }),
                )
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::{Preferences, StartupConnection, ThemePreset};
    use gpui_kit::{TestAppContext, base::Root, point, size};

    // Exercise the data views without opening a network connection or writing settings.
    struct Fixture(Entity<Workspace>);

    impl gpui_kit::Render for Fixture {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.0.update(cx, |view, cx| {
                let theme = Palette::new(true, 0xF97316, ThemePreset::Graphite);
                let body = match view.traffic.view {
                    TrafficView::Flow => view.traffic_flow(theme, window, cx),
                    TrafficView::Heatmap => view.traffic_heatmap(theme, window, cx),
                    TrafficView::Statistics => view.traffic_statistics(theme, window, cx),
                };
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .child(div().min_h_0().flex_1().child(body))
                    .child(view.traffic_history(theme, window, cx))
            })
        }
    }

    // CPU time to prepare frames in the GPUI test renderer, excluding presentation.
    #[gpui_kit::test]
    #[ignore = "manual Flow frame timing probe"]
    fn flow_frame_probe(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let mut workspace = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| {
                let mut view = Workspace::from_preferences(
                    window,
                    cx,
                    None,
                    Preferences {
                        startup_connection: StartupConnection::Disconnected,
                        animations: true,
                        check_updates: false,
                        ..Default::default()
                    },
                    None,
                );
                let mut data = TrafficSnapshot {
                    start_ms: 10_000,
                    end_ms: 40_000,
                    ..Default::default()
                };
                for id in 0..40 {
                    let stats = TrafficStats {
                        topics: 1,
                        active: 1,
                        messages: 4000,
                        rate: 130.,
                        throughput: 65_000.,
                        last_ms: data.end_ms,
                        ..Default::default()
                    };
                    data.total.merge(&stats);
                    data.rows.push(TrafficRow {
                        id: id + 1,
                        path: format!("site-{}/line-{}", id / 5, id % 5).into(),
                        stats,
                        ..Default::default()
                    });
                }
                view.traffic.tree = Arc::new(tree::project(&data, "test", None, 4, 50, 10));
                view.traffic.view = TrafficView::Flow;
                view.preferences.traffic.packets = true;
                view.traffic.data = Arc::new(data);
                view
            });
            workspace = Some(view.clone());
            let fixture = cx.new(|_| Fixture(view));
            Root::new(fixture, window, cx)
        });
        let workspace = workspace.unwrap();
        cx.simulate_resize(size(px(1440.), px(1000.)));
        let mut times = Vec::new();
        for n in 0..250 {
            if n % 60 == 0 {
                workspace.update(cx, |v, cx| {
                    let s = &mut v.traffic;
                    s.tree = Arc::new(tree::project(&s.data, "test", None, 4, 50, 10));
                    cx.notify();
                });
            }
            let elapsed = cx.update(|window, cx| {
                assert!(!cx.reduce_motion());
                let start = Instant::now();
                window.draw(cx).clear(cx);
                start.elapsed()
            });
            if n >= 10 {
                times.push(elapsed);
            }
        }
        assert!(cx.debug_bounds("mqtt-flow-node-8").is_some());
        times.sort();
        println!(
            "Flow CPU draw over 240 frames: median {:?}, p95 {:?}, p99 {:?}",
            times[120], times[228], times[237]
        );
    }

    #[gpui_kit::test]
    fn traffic_interactions_use_the_same_snapshot(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let mut workspace = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| {
                let mut view = Workspace::from_preferences(
                    window,
                    cx,
                    None,
                    Preferences {
                        startup_connection: StartupConnection::Disconnected,
                        animations: false,
                        ..Default::default()
                    },
                    None,
                );
                let mut data = TrafficSnapshot {
                    start_ms: 10_000,
                    end_ms: 40_000,
                    ..Default::default()
                };
                for id in 1..=64u32 {
                    let stats = TrafficStats {
                        topics: 1,
                        messages: id.into(),
                        rate: id as f64,
                        ..Default::default()
                    };
                    data.total.merge(&stats);
                    data.rows.push(TrafficRow {
                        id,
                        path: format!("plant/{id:02}").into(),
                        stats,
                        ..Default::default()
                    });
                }
                data.series = [10_000, 20_000, 30_000]
                    .map(|time_ms| TrafficPoint {
                        time_ms,
                        rate: 24.,
                        ..Default::default()
                    })
                    .to_vec();
                data.selected_series = data.series.clone();
                view.traffic.tree = Arc::new(tree::project(&data, "test", None, 4, 50, 10));
                view.traffic.data = Arc::new(data);
                view.traffic.view = TrafficView::Flow;
                view
            });
            workspace = Some(view.clone());
            let fixture = cx.new(|_| Fixture(view));
            Root::new(fixture, window, cx)
        });
        let view = workspace.unwrap();
        cx.simulate_resize(size(px(1080.), px(670.)));
        let draw = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|window, cx| {
                window.refresh();
                window.draw(cx).clear(cx)
            })
        };
        draw(cx);
        draw(cx);
        let branch = cx.debug_bounds("mqtt-flow-node-1").expect("flow branch");
        assert!(cx.debug_bounds("mqtt-flow-node-2").is_some());
        cx.simulate_click(branch.center(), Default::default());
        draw(cx);
        cx.simulate_click(
            point(branch.right() - px(9.), branch.center().y),
            Default::default(),
        );
        draw(cx);
        assert!(cx.debug_bounds("mqtt-flow-node-2").is_none());
        view.update(cx, |v, cx| {
            assert_eq!(v.traffic.selected.as_deref(), Some("plant"));
            v.traffic.selected = None;
            v.traffic.view = TrafficView::Heatmap;
            cx.notify();
        });
        draw(cx);
        draw(cx);
        let group = cx.debug_bounds("traffic-heat-4").expect("top-level group");
        assert!(group.size.width > px(600.));
        cx.simulate_click(group.center(), Default::default());
        assert_eq!(
            view.read_with(cx, |v, _| v.traffic.selected.clone())
                .as_deref(),
            Some("plant")
        );
        let plot = cx.debug_bounds("traffic-time-plot").unwrap();
        let cursor = |x: f32| point(plot.origin.x + plot.size.width * x, plot.center().y);
        cx.simulate_mouse_down(cursor(0.25), MouseButton::Left, Default::default());
        cx.simulate_mouse_move(cursor(0.75), MouseButton::Left, Default::default());
        draw(cx);
        cx.simulate_mouse_up(cursor(0.75), MouseButton::Left, Default::default());
        view.update(cx, |v, cx| {
            assert_eq!(v.traffic.paused, Some(32_500));
            assert_eq!(v.traffic.window_secs, 15);
            v.traffic.view = TrafficView::Statistics;
            cx.notify();
        });
        draw(cx);
        assert!(cx.debug_bounds("traffic-record-64").is_some());
        assert!(cx.debug_bounds("traffic-record-1").is_none());
        let sort = cx.debug_bounds("traffic-sort-0").unwrap();
        cx.simulate_click(sort.center(), Default::default());
        draw(cx);
        let first = cx.debug_bounds("traffic-record-1").unwrap();
        cx.simulate_click(first.center(), Default::default());
        assert_eq!(
            view.read_with(cx, |v, _| v.traffic.selected.clone())
                .as_deref(),
            Some("plant/01")
        );
        let handle = cx.debug_bounds("traffic-width-0").unwrap().center();
        let moved = point(handle.x + px(33.), handle.y);
        cx.simulate_mouse_down(handle, MouseButton::Left, Default::default());
        cx.simulate_mouse_move(moved, MouseButton::Left, Default::default());
        cx.simulate_mouse_up(moved, MouseButton::Left, Default::default());
        draw(cx);
        assert!((cx.debug_bounds("traffic-width-0").unwrap().center().x - moved.x).abs() <= px(1.));
        cx.simulate_resize(size(px(620.), px(530.)));
        draw(cx);
        assert!(cx.debug_bounds("traffic-record-1").is_some());
        let button = cx.debug_bounds("traffic-collapse-history").unwrap();
        cx.simulate_click(button.center(), Default::default());
        draw(cx);
        assert!(cx.debug_bounds("traffic-time-plot").is_none());
    }

    #[test]
    fn drag_is_bounded_and_independent_of_direction() {
        let data = TrafficSnapshot {
            start_ms: 10_000,
            end_ms: 40_000,
            ..Default::default()
        };
        assert_eq!(selection(&data, 0.6, 0.2), Some((28_000, 12)));
        assert_eq!(selection(&data, -0.1, 1.1), Some((40_000, 30)));
        assert_eq!(selection(&data, 0.3, 0.31), None);
    }

    #[test]
    fn hover_reads_bucket_start_and_right_edge() {
        let points = [100, 200, 300].map(|time_ms| TrafficPoint {
            time_ms,
            ..Default::default()
        });
        assert!(sample(&points, 99).is_none());
        assert_eq!(sample(&points, 200).unwrap().time_ms, 200);
        assert_eq!(sample(&points, 400).unwrap().time_ms, 300);
    }
}

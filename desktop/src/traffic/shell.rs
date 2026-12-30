use super::*;
use crate::{
    settings::SettingsSection,
    workspace_view::{empty, toolbar_action, window_drag_area},
};
use gpui_kit::{
    Div, Focusable, Rgba,
    assets::IconName as Glyph,
    canvas,
    component::{
        input::Input,
        plot::{Curve, shape::Line},
        tooltip::Tooltip,
    },
};

pub(super) fn sparkline(
    series: &[TrafficPoint],
    metric: fn(&TrafficPoint) -> f64,
    color: Rgba,
) -> Div {
    let samples = series.iter().map(metric).collect::<Vec<_>>();
    let max = samples.iter().copied().fold(0., f64::max) * 1.12;
    div().w_full().h_full().child(
        canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                if samples.len() < 2 || max <= 0. {
                    return;
                }
                let h = bounds.size.height.as_f32() - 3.;
                let step = bounds.size.width.as_f32() / (samples.len() - 1) as f32;
                let points = samples
                    .iter()
                    .enumerate()
                    .map(|(i, x)| (step * i as f32, 1.5 + h * (1. - (x / max) as f32)))
                    .collect::<Vec<_>>();
                Line::new()
                    .data(points)
                    .x(|p: &(f32, f32)| Some(p.0))
                    .y(|p| Some(p.1))
                    .curve(Curve::Linear)
                    .stroke(color)
                    .stroke_width(px(1.35))
                    .paint(&bounds, window);
            },
        )
        .size_full(),
    )
}

fn count(value: u64) -> String {
    let raw = value.to_string();
    raw.chars()
        .enumerate()
        .fold(String::new(), |mut s, (i, c)| {
            if i > 0 && (raw.len() - i).is_multiple_of(3) {
                s.push(' ');
            }
            s.push(c);
            s
        })
}

impl Workspace {
    pub(crate) fn traffic_view(
        &self,
        theme: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let width = window.viewport_size().width.as_f32();
        let height = window.viewport_size().height.as_f32();
        let compact = width < 780.;
        let tiny = width < 510.;
        let narrow = width < 600.;
        let s = &self.traffic;
        let (filter_count, chips) = self.filter_chips(theme, cx);
        let bar = self.traffic_header(theme, window, filter_count, cx);
        let main = if self.monitor.session.is_none() || s.data.rows.is_empty() {
            let waiting = self.monitor.session.is_some() && s.data.end_ms == 0;
            let offline = !self.monitor.active();
            let filtered = s.focus.is_some()
                || !s.search.read(cx).value().is_empty()
                || s.filter != TrafficQuery::default()
                || s.inputs.iter().any(|e| !e.read(cx).value().is_empty());
            let (title, hint) = if offline && self.monitor.session.is_none() {
                (
                    t("Connect to a broker", "Maak verbinding met een broker"),
                    t(
                        "Traffic shows messages received by this connection.",
                        "Verkeer toont berichten die via deze verbinding binnenkomen.",
                    ),
                )
            } else if waiting {
                (t("Reading traffic…", "Verkeer ophalen…"), "")
            } else if filtered {
                (
                    t("No matching topics", "Geen overeenkomende topics"),
                    t(
                        "Change the filters or choose a wider time window.",
                        "Pas de filters aan of kies een groter tijdsvenster.",
                    ),
                )
            } else {
                (
                    t("No traffic in this period", "Geen verkeer in deze periode"),
                    t(
                        "Only messages observed on your subscriptions are shown.",
                        "Alleen berichten die via jouw abonnementen binnenkomen zijn zichtbaar.",
                    ),
                )
            };
            div()
                .size_full()
                .flex()
                .flex_col()
                .justify_center()
                .items_center()
                .child(empty(theme, IconName::ChartPie, title, hint))
                .when(offline, |d| {
                    d.child(
                        Button::new("traffic-connect")
                            .primary()
                            .label(tr("Connect broker"))
                            .on_click(cx.listener(|v, _, _, cx| v.connect(cx))),
                    )
                })
                .into_any_element()
        } else {
            match s.view {
                TrafficView::Flow => self.traffic_flow(theme, window, cx),
                TrafficView::Heatmap => self.traffic_heatmap(theme, window, cx),
                TrafficView::Statistics => self.traffic_statistics(theme, window, cx),
            }
        };
        let tabs = div()
            .debug_selector(|| "traffic-views".into())
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap_1()
            .rounded(px(10.))
            .h(px(36.))
            .p(px(3.))
            .bg(theme.input)
            .border_1()
            .border_color(theme.border)
            .children(TrafficView::ALL.map(|view| {
                let active = s.view == view;
                theme
                    .edit_target(("traffic-tab", view as usize), view.label())
                    .debug_selector(move || format!("traffic-tab-{}", view as usize))
                    .px(px(if compact { 9. } else { 13. }))
                    .h(px(28.))
                    .selected(active)
                    .text_size(px(12.))
                    .font_weight(if active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::MEDIUM
                    })
                    .text_color(if active {
                        theme.primary
                    } else {
                        theme.secondary
                    })
                    .when(active, |b| b.bg(theme.control))
                    .child(view.label())
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.traffic.view = view;
                        v.refresh_monitor();
                        cx.notify();
                    }))
            }));
        let show_metrics = !tiny
            && !(s.filters_open && height < 660. || s.history.compact_expanded && height < 520.);
        let summary = div().flex().items_center().flex_shrink_0().bg(theme.pane);
        let summary = if width >= 920. && show_metrics {
            summary.pl_3().gap_3().child(tabs).child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(self.traffic_metrics(theme, width - 260.)),
            )
        } else {
            summary
                .flex_col()
                .when(show_metrics, |row| {
                    row.child(self.traffic_metrics(theme, width).w_full())
                })
                .child(
                    div()
                        .flex()
                        .w_full()
                        .px_3()
                        .py_2()
                        .when(narrow, |v| v.justify_center())
                        .child(tabs),
                )
        };
        let panel = s
            .selected
            .as_ref()
            .filter(|_| s.drawer_ready)
            .map(|path| self.traffic_detail(path, theme, cx));
        let content = div()
            .flex_1()
            .min_h_0()
            .relative()
            .flex()
            .overflow_hidden()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_hidden()
                    .child(main),
            )
            .when_some(panel, |d, side| {
                d.child(side.when(width < 980., |side| {
                    side.absolute().right_0().top_0().bottom_0()
                }))
            });
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(bar)
            .when(s.filters_open, |d| {
                d.child(self.filter_panel(theme, narrow, window, cx).pt_2())
            })
            .children(chips.map(|row| row.when(!s.filters_open, |v| v.pt_2())))
            .child(summary)
            .when(s.data.truncated, |d| {
                let warning = t(
                    "Partial history · Some samples are outside the retention or storage limit.",
                    "Onvolledige historie · Een deel valt buiten de bewaar- of opslaglimiet.",
                );
                d.child(
                    div()
                        .bg(theme.pane)
                        .px_4()
                        .pb_1()
                        .text_size(px(11.))
                        .text_color(theme.amber)
                        .child(warning),
                )
            })
            .child(content)
            .when(!(s.filters_open && height < 590.), |d| {
                d.child(self.traffic_history(theme, window, cx))
            })
            .into_any_element()
    }

    fn traffic_header(
        &self,
        theme: Palette,
        window: &Window,
        filter_count: usize,
        cx: &mut Context<Self>,
    ) -> Div {
        let s = &self.traffic;
        let paused = s.paused.is_some();
        let width = window.viewport_size().width.as_f32();
        let compact = width < 780.;
        let tiny = width < 510.;
        let narrow = width < 600.;
        let focused = s.search.read(cx).focus_handle(cx).is_focused(window);
        let filter_color = if s.filters_open || filter_count > 0 {
            theme.accent
        } else {
            theme.secondary
        };
        let search = theme
            .surface()
            .id("traffic-search-group")
            .debug_selector(|| "traffic-search-group".into())
            .bg(theme.input)
            .h(px(36.))
            .rounded(px(10.))
            .flex()
            .items_center()
            .min_w_0()
            .p(px(3.))
            .gap_1()
            .when(narrow, |v| v.w_full())
            .when(!narrow, |v| {
                v.w(px((width * 0.42).min(446.))).flex_shrink(1.)
            })
            .when(focused, |v| {
                v.border_color(Hsla::from(theme.accent).opacity(0.7))
            })
            .child(
                Input::new(&s.search)
                    .small()
                    .appearance(false)
                    .focus_bordered(false)
                    .cleanable(true)
                    .prefix(
                        theme
                            .icon(
                                IconName::Search,
                                if focused { theme.accent } else { theme.muted },
                            )
                            .size(px(15.)),
                    )
                    .aria_label(t("Topic or MQTT filter", "Topic of MQTT-filter"))
                    .when(
                        width >= 960. && !focused && s.search.read(cx).value().is_empty(),
                        |input| {
                            input.suffix(
                                div()
                                    .px_1()
                                    .rounded(px(4.))
                                    .border_1()
                                    .border_color(theme.border)
                                    .text_size(px(10.))
                                    .text_color(theme.secondary)
                                    .child(if cfg!(target_vendor = "apple") {
                                        "⌘F"
                                    } else {
                                        "Ctrl+F"
                                    }),
                            )
                        },
                    )
                    .flex_1()
                    .min_w_0(),
            )
            .child(div().w(px(1.)).h(px(16.)).flex_shrink_0().bg(theme.border))
            .child(
                theme
                    .edit_target("traffic-filters", "Filters")
                    .debug_selector(|| "traffic-filters".into())
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .h(px(28.))
                    .px_2()
                    .flex_shrink_0()
                    .text_color(filter_color)
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .selected(s.filters_open)
                    .when(s.filters_open, |b| b.bg(theme.selected))
                    .child(theme.icon(Glyph::ListFilter, filter_color).size(px(15.)))
                    .when(width >= 740. || narrow, |b| b.child("Filters"))
                    .when(filter_count > 0, |b| {
                        b.child(
                            div()
                                .rounded_full()
                                .debug_selector(|| "traffic-filter-count".into())
                                .min_w(px(17.))
                                .h(px(17.))
                                .line_height(px(17.))
                                .text_center()
                                .px_1()
                                .bg(theme.accent_fill)
                                .text_color(theme.on_accent)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(10.))
                                .child(filter_count.to_string()),
                        )
                    })
                    .tooltip(|w, cx| {
                        Tooltip::new(t(
                            "Topic, subscription, QoS and activity",
                            "Topic, abonnement, QoS en activiteit",
                        ))
                        .build(w, cx)
                    })
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.traffic.filters_open = !v.traffic.filters_open;
                        cx.notify();
                    })),
            );
        let back = Button::new("traffic-back")
            .small()
            .ghost()
            .icon(IconName::ChevronLeft)
            .text_color(theme.secondary)
            .when(!compact, |b| b.label("Monitor"))
            .tooltip(tr("Back to Monitor"))
            .on_click(cx.listener(|v, _, w, cx| v.go_back(w, cx)));
        let row = div()
            .debug_selector(|| "traffic-main-row".into())
            .flex()
            .flex_shrink_0()
            .items_center()
            .h(px(52.))
            .gap_2()
            .child(back)
            .when(!compact, |b| {
                b.child(div().h(px(17.)).w(px(1.)).bg(theme.border).mr_1())
            })
            .when(!tiny, |b| {
                b.child(theme.icon(Glyph::Network, theme.accent).size(px(16.)))
            })
            .child(div().font_weight(FontWeight::SEMIBOLD).child(tr("Traffic")))
            .child(window_drag_area("traffic-drag").flex_1());
        let actions = div()
            .flex()
            .items_center()
            .gap_2()
            .flex_shrink_0()
            .child(self.broker_selector(theme, width < 1000., cx))
            .child(
                Button::new("traffic-live")
                    .ghost()
                    .icon(if paused { Glyph::Play } else { Glyph::Pause })
                    .text_color(if paused {
                        theme.accent
                    } else {
                        theme.secondary
                    })
                    .when(!compact, |b| {
                        b.label(if paused {
                            t("Go live", "Naar live")
                        } else {
                            "Live"
                        })
                    })
                    .tooltip(if paused {
                        t("Return to live", "Terug naar live")
                    } else {
                        t("Pause display", "Weergave pauzeren")
                    })
                    .on_click(cx.listener(move |v, _, _, cx| {
                        let end = v.traffic.data.end_ms;
                        v.traffic_range(
                            (!paused && end > 0).then_some(end),
                            v.traffic.window_secs,
                            cx,
                        );
                    })),
            )
            .child(
                toolbar_action("traffic-settings", IconName::Settings2, tr("Settings")).on_click(
                    cx.listener(|v, _, window, cx| {
                        v.navigate(Page::Settings, window, cx);
                        v.select_settings_section(SettingsSection::Traffic, window, cx);
                    }),
                ),
            );
        let bar = div()
            .debug_selector(|| "traffic-header".into())
            .flex()
            .flex_col()
            .flex_shrink_0()
            .px_3()
            .bg(theme.title_bar)
            .border_b_1()
            .border_color(theme.border);
        if narrow {
            bar.child(row.child(actions)).child(search).pb_2()
        } else {
            bar.child(
                row.child(search)
                    .child(window_drag_area("traffic-drag-right").flex_1())
                    .child(actions),
            )
        }
    }

    fn traffic_metrics(&self, theme: Palette, width: f32) -> Div {
        let data = &self.traffic.data;
        let v = data.total;
        let show_sparklines = width >= 940.;
        let short = width < 820. || (show_sparklines && width < 1080.);
        let recent = t(
            "Activity over the last 5 seconds of the window",
            "Activiteit in de laatste 5 seconden van het venster",
        );
        let period = t(
            "Filtered totals in the displayed time window",
            "Gefilterde totalen in het getoonde tijdsvenster",
        );
        type Series = fn(&TrafficPoint) -> f64;
        let metrics: [(&str, String, &str, Option<Series>); 6] = [
            (
                t("Messages/s", "Berichten/s"),
                rate(v.rate).trim_end_matches("/s").to_owned(),
                recent,
                Some(|p| p.rate),
            ),
            (
                t("Throughput", "Doorvoer"),
                format!("{}/s", bytes(v.throughput)),
                recent,
                Some(|p| p.throughput),
            ),
            (
                t("Active topics", "Actieve topics"),
                count(v.active as u64),
                recent,
                Some(|p| p.active as f64),
            ),
            (
                t("Total topics", "Alle topics"),
                count(v.topics as u64),
                period,
                None,
            ),
            (tr("Messages"), count(v.messages), period, None),
            (
                t("Data received", "Ontvangen"),
                bytes(v.bytes as f64),
                period,
                None,
            ),
        ];
        div()
            .flex()
            .items_center()
            .flex_shrink_0()
            .bg(theme.pane)
            .py_3()
            .children(metrics.into_iter().enumerate().map(
                |(i, (label, value, description, series))| {
                    let mut hint = format!("{label} · {description}");
                    if let Some(get) = series
                        && data.series.len() >= 4
                    {
                        let n = data.series.len() / 2;
                        let early = data.series[..n].iter().map(get).sum::<f64>();
                        let late = data.series[data.series.len() - n..]
                            .iter()
                            .map(get)
                            .sum::<f64>();
                        if early > 0. {
                            let delta = 100. * (late / early - 1.);
                            hint.push_str(&format!(
                                "\n{} {delta:+.1}%",
                                t(
                                    "Second half vs first half",
                                    "Tweede helft t.o.v. eerste helft"
                                )
                            ));
                        }
                    }
                    div()
                        .id(("traffic-counter", i))
                        .flex()
                        .items_center()
                        .flex_1()
                        .min_w_0()
                        .when(i > 0, |cell| cell.border_l_1().border_color(theme.border))
                        .px(px(if short { 8. } else { 16. }))
                        .gap_1()
                        .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .gap_1()
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .line_height(px(14.))
                                        .text_color(theme.secondary)
                                        .truncate()
                                        .child(label),
                                )
                                .child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_size(px(if short { 14. } else { 18. }))
                                        .line_height(px(22.))
                                        .truncate()
                                        .child(value),
                                ),
                        )
                        .when_some(series.filter(|_| show_sparklines), |d, get| {
                            d.child(div().w(px(46.)).h(px(23.)).child(sparkline(
                                &data.series,
                                get,
                                theme.accent,
                            )))
                        })
                },
            ))
    }
}

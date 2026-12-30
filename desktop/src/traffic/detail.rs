use super::*;
use crate::preferences::ChartSource;
use gpui_kit::{ClipboardItem, Div};

pub(super) struct Detail {
    stats: TrafficStats,
    hottest: Vec<(String, u64)>,
    preview: Option<(String, String)>,
    chart: Option<ChartSource>,
}

impl Detail {
    pub(super) fn read(
        path: &str,
        data: &TrafficSnapshot,
        session: &MonitorSession,
    ) -> Option<Self> {
        let mut stats = TrafficStats::default();
        let mut children = std::collections::HashMap::<&str, u64>::new();
        let mut latest: Option<&TrafficRow> = None;
        for row in data.rows.iter().filter(|r| under(&r.path, path)) {
            stats.merge(&row.stats);
            if row.stats.messages > 0 && latest.is_none_or(|r| r.last_sequence < row.last_sequence)
            {
                latest = Some(row);
            }
            if let Some(suffix) = row
                .path
                .strip_prefix(path)
                .and_then(|s| s.strip_prefix('/'))
            {
                *children
                    .entry(suffix.split('/').next().unwrap_or_default())
                    .or_default() += row.stats.messages;
            }
        }
        if stats.topics == 0 {
            return None;
        }
        let mut hot = children.into_iter().collect::<Vec<_>>();
        let by_volume = |a: &(&str, u64), b: &(&str, u64)| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0));
        if hot.len() > 4 {
            hot.select_nth_unstable_by(4, by_volume);
            hot.truncate(4);
        }
        hot.sort_unstable_by(by_volume);
        let hottest = hot
            .into_iter()
            .map(|(name, n)| (name.to_owned(), n))
            .collect();
        let mut chart = None;
        let preview = latest
            .and_then(|r| session.detail_at(r.id, r.last_sequence))
            .and_then(|m| {
                if !m.binary
                    && !m.truncated
                    && m.topic == path
                    && let Some(text) = m.preview.as_deref()
                    && let Ok(json) = serde_json::from_str(text)
                    && let Some(field) = crate::charts::numeric_fields(Some(&json)).first()
                {
                    chart = Some(ChartSource {
                        topic: path.into(),
                        pointer: field.pointer.clone(),
                        ..Default::default()
                    });
                }
                m.preview
                    .map(|text| (m.topic, text.chars().take(360).collect()))
            });
        Some(Self {
            stats,
            hottest,
            preview,
            chart,
        })
    }
}

fn stamp(ms: u64) -> String {
    chrono::DateTime::from_timestamp_millis(ms as i64)
        .filter(|_| ms != 0)
        .map(|v| {
            v.with_timezone(&chrono::Local)
                .format("%H:%M:%S%.3f")
                .to_string()
        })
        .unwrap_or_else(|| "—".into())
}

impl Workspace {
    fn open_observed_topic(&mut self, path: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(chain) = self
            .monitor
            .session
            .as_ref()
            .and_then(|s| s.traffic_topic_chain(path))
        else {
            self.report(
                t("Topic no longer available.", "Topic niet meer beschikbaar.").into(),
                true,
                cx,
            );
            return;
        };
        self.navigate(Page::Monitor, w, cx);
        self.close_terminal(w, cx);
        self.reset_message_history();
        let Some((&id, ancestors)) = chain.split_last() else {
            return;
        };
        self.monitor.reveal(id, ancestors);
        if !self.search.read(cx).value().is_empty() {
            self.search
                .update(cx, |input, cx| input.set_value("", w, cx));
        }
        self.tree_cursor = Some(id);
        self.compact_inspector = Self::single_pane(w);
        self.sync_open_topic();
        self.show_panel(crate::panel_motion::Panel::Detail, true, cx);
        self.refresh_monitor();
    }

    pub(super) fn traffic_menu(
        &self,
        path: String,
        cx: &mut Context<Self>,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + use<> {
        let owner = cx.weak_entity();
        move |mut menu, _, _| {
            for (i, label) in [
                t("Show details", "Details tonen"),
                t("Focus branch", "Tak uitlichten"),
                t("Open in Monitor", "Openen in Monitor"),
                tr("Copy topic path"),
            ]
            .into_iter()
            .enumerate()
            {
                let owner = owner.clone();
                let path = path.clone();
                menu = menu.item(PopupMenuItem::new(label).on_click(move |_, w, cx| {
                    let _ = owner.update(cx, |v, cx| match i {
                        0 => v.traffic_select(path.clone(), cx),
                        1 => v.traffic_focus(Some(path.clone()), cx),
                        2 => v.open_observed_topic(&path, w, cx),
                        _ => cx.write_to_clipboard(ClipboardItem::new_string(path.clone())),
                    });
                }));
            }
            menu
        }
    }

    pub(super) fn traffic_detail(&self, path: &str, theme: Palette, cx: &mut Context<Self>) -> Div {
        let full = path.to_owned();
        let focus = path.to_owned();
        let data = &self.traffic.data;
        let mut body = div()
            .flex()
            .flex_col()
            .gap_3()
            .p_3()
            .min_w_0()
            .child(self.topic_card(
                cx,
                theme,
                path,
                div().child(self.copy_topic_button(path, theme, cx)),
            ))
            .child(
                div()
                    .flex()
                    .gap_1()
                    .flex_wrap()
                    .child(
                        Button::new("traffic-open")
                            .small()
                            .outline()
                            .label(t("Open in Monitor", "Openen in Monitor"))
                            .on_click(
                                cx.listener(move |v, _, w, cx| v.open_observed_topic(&full, w, cx)),
                            ),
                    )
                    .child(
                        Button::new("traffic-focus")
                            .small()
                            .outline()
                            .label(t("Focus branch", "Tak uitlichten"))
                            .on_click(cx.listener(move |v, _, _, cx| {
                                v.traffic_focus(Some(focus.clone()), cx)
                            })),
                    ),
            );
        if let Some(detail) = &self.traffic.detail {
            let s = detail.stats;
            let span = data.end_ms.saturating_sub(data.start_ms).max(1) as f64 / 1000.;
            let labels = [
                (t("Messages/s", "Berichten/s"), rate(s.rate)),
                (
                    t("Throughput", "Doorvoer"),
                    format!("{}/s", bytes(s.throughput)),
                ),
                (
                    t("Average", "Gemiddeld"),
                    format!("{}/s", bytes(s.bytes as f64 / span)),
                ),
                (
                    t("Messages · share", "Berichten · aandeel"),
                    format!(
                        "{} · {:.1}%",
                        s.messages,
                        100. * s.messages as f64 / data.total.messages.max(1) as f64
                    ),
                ),
                (
                    t("Payload min / avg / max", "Payload min / gem / max"),
                    if s.messages == 0 {
                        "—".into()
                    } else {
                        format!(
                            "{} / {} / {}",
                            bytes(s.min_size as f64),
                            bytes(s.bytes as f64 / s.messages as f64),
                            bytes(s.max_size as f64)
                        )
                    },
                ),
                (t("First seen", "Eerst gezien"), stamp(s.first_ms)),
                (t("Last seen", "Laatst gezien"), stamp(s.last_ms)),
                (
                    "QoS 0 / 1 / 2",
                    format!("{} / {} / {}", s.qos[0], s.qos[1], s.qos[2]),
                ),
                ("Retained", s.retained.to_string()),
            ];
            body = body
                .child(div().h(px(38.)).flex_shrink_0().child(shell::sparkline(
                    &data.selected_series,
                    |p| p.rate,
                    theme.accent,
                )))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1p5()
                        .children(labels.map(|(label, value)| {
                            div()
                                .flex()
                                .flex_wrap()
                                .justify_between()
                                .gap_1()
                                .text_size(px(12.))
                                .child(div().text_color(theme.secondary).child(label))
                                .child(div().font_weight(FontWeight::MEDIUM).child(value))
                        })),
                );
            if !detail.hottest.is_empty() {
                body = body
                    .child(
                        div()
                            .text_color(theme.secondary)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(t("Busiest branches", "Drukste takken")),
                    )
                    .child(div().flex().flex_col().gap_1().children(
                        detail.hottest.iter().enumerate().map(|(i, (segment, n))| {
                            let target = format!("{path}/{segment}");
                            theme
                                .edit_target(("traffic-child", i), target.clone())
                                .w_full()
                                .px_1()
                                .py_1()
                                .gap_1()
                                .child(div().flex_1().truncate().text_color(theme.accent).child(
                                    if segment.is_empty() {
                                        "∅".to_string()
                                    } else {
                                        segment.clone()
                                    },
                                ))
                                .child(n.to_string())
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    v.traffic_select(target.clone(), cx)
                                }))
                        }),
                    ));
            }
            body = body.child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.secondary)
                    .child(t("Last payload", "Laatste payload")),
            );
            if let Some((source, text)) = &detail.preview {
                body = body
                    .when(source != path, |b| {
                        b.child(div().text_size(px(11.)).truncate().child(source.clone()))
                    })
                    .child(
                        theme
                            .surface()
                            .p_2()
                            .text_size(px(12.))
                            .overflow_hidden()
                            .child(text.clone()),
                    );
            } else {
                body = body.child(
                    div()
                        .text_color(theme.muted)
                        .child(t("Preview unavailable", "Voorbeeld niet beschikbaar")),
                );
            }
            if let Some(chart) = detail.chart.clone() {
                body = body.child(
                    Button::new("traffic-chart")
                        .small()
                        .outline()
                        .icon(IconName::LayoutDashboard)
                        .label(tr("Add to Dashboard"))
                        .on_click(cx.listener(move |v, _, w, cx| {
                            v.navigate(Page::Dashboard, w, cx);
                            v.edit_chart(None, Some(chart.clone()), w, cx);
                        })),
                );
            }
        } else if self.traffic.data.end_ms > 0 {
            body = body.child(div().text_color(theme.muted).child(t(
                "No samples for this selection yet.",
                "Nog geen metingen voor deze selectie.",
            )));
        }
        div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .h_full()
            .w(px(315.))
            .max_w_full()
            .bg(theme.pane)
            .border_l_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex()
                    .px_3()
                    .items_center()
                    .h(px(38.))
                    .flex_shrink_0()
                    .justify_between()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(t("Traffic details", "Verkeersdetails")),
                    )
                    .child(
                        Button::new("traffic-close")
                            .small()
                            .ghost()
                            .icon(IconName::Close)
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.traffic.selected = None;
                                v.traffic.detail = None;
                                v.refresh_monitor();
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .id("traffic-sidebar")
                    .overflow_y_scroll()
                    .child(body),
            )
    }
}

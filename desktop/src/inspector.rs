use crate::i18n::tr;
mod compare;
pub(crate) use compare::Comparison;

use gpui_kit::{assets::IconName as Glyph, base::SelectableText};
use std::time::{Duration, Instant};

use chrono::{DateTime, Local, Utc};
use gpui_kit::component::{
    Disableable, Icon, IconName, Sizable, WindowExt,
    button::{Button, ButtonCustomVariant, ButtonVariant, ButtonVariants},
    checkbox::Checkbox,
    collapsible::Collapsible,
    input::{Editor, Input},
    list::ListItem,
    menu::{DropdownMenu, PopupMenuItem},
    notification::Notification,
    resizable::{HandleEdge, resize_handle},
    scroll::{ScrollableElement, Scrollbar},
    tooltip::Tooltip,
};
use gpui_kit::{
    AnyElement, App, ClipboardItem, Context, Div, FontWeight, Hsla, MouseButton, MouseDownEvent,
    ScrollHandle, SharedString, Window, div, prelude::*, px, uniform_list,
};
use mqtt_monitor::ConnectionState;

use crate::icons::MonitorIcon;
use crate::inspector_payload::{ByteView, json_text, line_numbers};
use crate::monitor::Inspection;
use crate::panel_motion::{Panel, PanelResize};
use crate::preferences::{ChartSource, qos_level};
use crate::settings::SettingsSection;
use crate::theme::Palette;
use crate::workspace::{Page, Workspace};
use crate::workspace_view::empty;

#[derive(Clone)]
struct RetainedTarget {
    session: std::sync::Weak<mqtt_monitor::MonitorSession>,
    id: u32,
    sequence: u64,
    topic: String,
}

pub(crate) const PAYLOAD_FONT: &str = if cfg!(target_os = "ios") {
    "Fira Mono"
} else if cfg!(target_os = "linux") {
    "DejaVu Sans Mono"
} else {
    "Menlo"
};
const PANEL_DIVIDER_HEIGHT: f32 = 14.0;

#[derive(PartialEq)]
enum CopyTarget {
    Topic(String),
    Level(String, usize, gpui_kit::Point<gpui_kit::Pixels>),
    Payload(u64),
    History(u64),
}

#[derive(Default)]
pub(crate) struct InspectorCopy {
    request: u64,
    confirmed: Option<CopyTarget>,
    pub(crate) hovered_level: Option<usize>,
}

impl InspectorCopy {
    pub(crate) fn begin(&mut self) -> u64 {
        self.request += 1;
        self.confirmed = None;
        self.request
    }
}

impl Workspace {
    pub fn inspector(
        &self,
        theme: Palette,
        width: f32,
        height: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if let Some(terminal) = &self.terminal {
            return self.terminal_view(terminal, theme, width, cx);
        }
        let (weights, moving) = self.panels.sample(Instant::now());
        if moving {
            window.request_animation_frame();
        }
        let header_height = self.pane_header_height();
        let dividers = Panel::ALL
            .iter()
            .filter(|&&panel| self.panels.is_open(panel))
            .count()
            .saturating_sub(1);
        let body_space = (height
            - header_height * Panel::ALL.len() as f32
            - PANEL_DIVIDER_HEIGHT * dividers as f32)
            .max(0.0);

        div()
            .size_full()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .bg(theme.pane)
            .overflow_hidden()
            .children(Panel::ALL.into_iter().map(|panel| {
                let open = self.panels.is_open(panel);
                let preceding = open
                    .then(|| {
                        Panel::ALL[..panel.index()]
                            .iter()
                            .copied()
                            .rev()
                            .find(|&previous| self.panels.is_open(previous))
                    })
                    .flatten();
                let body_height = weights[panel.index()] * body_space;
                let icon: Icon = match panel {
                    Panel::Detail => IconName::Info.into(),
                    Panel::Publish => MonitorIcon::Publish.into(),
                };
                let symbol_color = if open { theme.accent } else { theme.muted };
                div()
                    .flex_shrink_0()
                    .when_some(preceding, |section, before| {
                        section.child(
                            div().relative().h(px(PANEL_DIVIDER_HEIGHT)).child(
                                resize_handle::<(), Workspace>(
                                    ("panel-divider", panel.index()),
                                    gpui_kit::Axis::Vertical,
                                )
                                .inside(HandleEdge::Leading)
                                .debug_selector(|| format!("mqtt-panel-divider-{}", panel.index()))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |view, event: &MouseDownEvent, _, _| {
                                        view.panel_resize = Some(PanelResize {
                                            before,
                                            after: panel,
                                            origin: event.position.y.as_f32(),
                                            available: body_space,
                                            weights,
                                        });
                                    }),
                                ),
                            ),
                        )
                    })
                    .child(
                        Collapsible::new()
                            .open(body_height > 0.5)
                            .child(
                                Button::new(("panel", panel.index()))
                                    .ghost()
                                    .w_full()
                                    .justify_start()
                                    .h(px(header_height))
                                    .px_4()
                                    .gap(px(9.0))
                                    .rounded(px(0.0))
                                    .bg(if open { theme.surface } else { theme.pane })
                                    .border_b_1()
                                    .border_color(theme.border)
                                    .cursor_pointer()
                                    .child(
                                        div()
                                            .size(px(23.0))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .rounded(px(6.0))
                                            .bg(if open {
                                                Hsla::from(theme.accent).opacity(0.14)
                                            } else {
                                                theme.surface.into()
                                            })
                                            .child(theme.icon(icon, symbol_color).size(px(13.0))),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(if open {
                                                theme.primary
                                            } else {
                                                theme.secondary
                                            })
                                            .text_size(px(13.0))
                                            .child(panel.name()),
                                    )
                                    .child(
                                        theme
                                            .icon(
                                                if open {
                                                    IconName::ChevronDown
                                                } else {
                                                    IconName::ChevronRight
                                                },
                                                theme.muted,
                                            )
                                            .size(px(14.0)),
                                    )
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        view.toggle_panel(panel, cx)
                                    })),
                            )
                            .when(body_height > 0.5, |section| {
                                let body = match panel {
                                    Panel::Detail => self.message_inspector(theme, width, cx),
                                    Panel::Publish => self.publish_panel(theme, body_height, cx),
                                };
                                section.content(
                                    div()
                                        .id(("panel-scroll", panel.index()))
                                        .h(px(body_height))
                                        .w_full()
                                        .when(panel == Panel::Publish, |body| {
                                            body.overflow_y_scroll()
                                        })
                                        .child(body),
                                )
                            }),
                    )
            }))
            .into_any_element()
    }

    fn message_inspector(&self, theme: Palette, width: f32, cx: &mut Context<Self>) -> AnyElement {
        if self.monitor.selected.is_none() {
            return self.message_detail(theme, width, cx);
        }

        let history_open = self.message_history_open;
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .px_3()
                    .py_2()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_between()
                    .flex_wrap()
                    .gap_2()
                    .border_b_1()
                    .border_color(theme.border)
                    .child(
                        segment_group(theme)
                            .child(
                                tab(
                                    "message-tab",
                                    tr("Message"),
                                    Glyph::FileText,
                                    !history_open,
                                    theme,
                                )
                                .on_click(cx.listener(
                                    |view, _, _, cx| {
                                        view.comparison = Comparison::default();
                                        view.message_history_open = false;
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                tab(
                                    "history-tab",
                                    tr("History"),
                                    MonitorIcon::History,
                                    history_open,
                                    theme,
                                )
                                .debug_selector(|| "mqtt-message-history-tab".into())
                                .on_click(cx.listener(
                                    |view, _, _, cx| {
                                        view.message_history_open = true;
                                        view.start_history(cx);
                                        view.refresh_monitor();
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                tab("terminal-tab", "Terminal", Glyph::Terminal, false, theme)
                                    .debug_selector(|| "mqtt-terminal-tab".into())
                                    .on_click(cx.listener(|view, _, window, cx| {
                                        view.comparison = Comparison::default();
                                        view.open_terminal(window, cx);
                                    })),
                            ),
                    )
                    .when(
                        !history_open && self.monitor.history_sequence.is_some(),
                        |bar| {
                            bar.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .when_some(self.monitor.historical.as_ref(), |row, history| {
                                        row.child(theme.badge(
                                            format!("#{}", history.message.topic_sequence),
                                            theme.accent,
                                        ))
                                    })
                                    .child(
                                        Button::new("show-latest")
                                            .debug_selector(|| "mqtt-show-latest-message".into())
                                            .small()
                                            .ghost()
                                            .label(tr("Show Latest"))
                                            .on_click(cx.listener(|view, _, _, cx| {
                                                view.monitor.select_history(None);
                                                view.refresh_monitor();
                                                cx.notify();
                                            })),
                                    ),
                            )
                        },
                    ),
            )
            .child(if history_open {
                div()
                    .flex_1()
                    .min_h_0()
                    .child(self.message_history(theme, width, cx))
                    .into_any_element()
            } else {
                div()
                    .id("message-detail-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(self.message_detail(theme, width, cx))
                    .into_any_element()
            })
            .into_any_element()
    }

    fn message_detail(&self, theme: Palette, width: f32, cx: &mut Context<Self>) -> AnyElement {
        if self.monitor.history_sequence.is_some() && self.monitor.historical.is_none() {
            return centered_empty(
                theme,
                IconName::Undo2,
                tr("Loading message…"),
                tr("Opening the selected entry from history."),
            )
            .into_any_element();
        }
        let Some(inspection) = self
            .monitor
            .historical
            .as_ref()
            .or(self.monitor.detail.as_ref())
        else {
            return if let Some(path) = self.monitor.selected_path.as_ref() {
                div()
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(self.topic_card(
                        cx,
                        theme,
                        path,
                        div().child(self.copy_topic_button(path, theme, cx)),
                    ))
                    .child(
                        div()
                            .w_full()
                            .py_6()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .size(px(38.0))
                                    .rounded(px(10.0))
                                    .border_1()
                                    .border_color(theme.border)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .bg(theme.surface)
                                    .child(
                                        theme
                                            .icon(MonitorIcon::Waiting, theme.muted)
                                            .size(px(19.0)),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(theme.secondary)
                                    .child(tr("No message on this topic yet")),
                            ),
                    )
                    .into_any_element()
            } else {
                centered_empty(
                    theme,
                    IconName::Inspector,
                    tr("No topic selected"),
                    tr("Select a topic to see its payload and delivery details."),
                )
                .into_any_element()
            };
        };
        let message = &inspection.message;
        let publish_topic = message.topic.clone();
        let pin_source = ChartSource {
            topic: message.topic.clone(),
            pointer: inspection
                .numeric_fields
                .first()
                .map_or_else(String::new, |field| field.pointer.clone()),
            ..ChartSource::default()
        };
        let received = received_time(message.received_at_ms);

        div()
            .when(self.payload_open && self.payload_bytes, |column| {
                column.h_full()
            })
            .p_3()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                self.topic_card(
                    cx,
                    theme,
                    &message.topic,
                    div()
                        .flex()
                        .gap_1()
                        .items_center()
                        .child(self.copy_topic_button(&message.topic, theme, cx))
                        .child(
                            quiet_action(
                                "draft-topic",
                                IconName::ArrowRight,
                                tr("Use topic in Publish"),
                                theme,
                            )
                            .with_size(px(20.0))
                            .on_click(cx.listener(
                                move |view, _, window, cx| {
                                    view.topic_input.update(cx, |input, cx| {
                                        input.set_value(publish_topic.clone(), window, cx)
                                    });
                                    view.show_panel(Panel::Publish, true, cx);
                                },
                            )),
                        )
                        .child(
                            quiet_action(
                                "pin-topic",
                                IconName::LayoutDashboard,
                                tr("Add to Dashboard"),
                                theme,
                            )
                            .with_size(px(20.0))
                            .disabled(inspection.numeric_fields.is_empty())
                            .on_click(cx.listener(
                                move |view, _, window, cx| {
                                    view.navigate(Page::Dashboard, window, cx);
                                    view.edit_chart(None, Some(pin_source.clone()), window, cx);
                                },
                            )),
                        ),
                ),
            )
            .child(
                theme
                    .surface()
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .py_2p5()
                            .child(metric(
                                theme,
                                Glyph::Database,
                                tr("Size"),
                                format_size(message.payload_size),
                            ))
                            .when_some(inspection.stats.as_ref(), |row, stats| {
                                row.child(separator(theme))
                                    .child(metric(
                                        theme,
                                        Glyph::Layers,
                                        tr("Messages"),
                                        stats.count.to_string(),
                                    ))
                                    .child(separator(theme))
                                    .child(metric(
                                        theme,
                                        Glyph::Activity,
                                        tr("Rate"),
                                        format_rate(stats.average_interval_ms),
                                    ))
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .items_center()
                            .px_3()
                            .py_2()
                            .border_t_1()
                            .border_color(theme.border)
                            .child(
                                div()
                                    .id("message-received-time")
                                    .flex()
                                    .items_center()
                                    .gap_1p5()
                                    .text_size(px(11.5))
                                    .text_color(theme.secondary)
                                    .child(theme.icon(Glyph::Clock, theme.muted).size(px(13.)))
                                    .child(received)
                                    .tooltip(|window, cx| {
                                        Tooltip::new(tr("Received in local time")).build(window, cx)
                                    }),
                            )
                            .when(width >= 455., |bar| bar.child(div().flex_1()))
                            .child(
                                div()
                                    .flex()
                                    .gap_3()
                                    .items_center()
                                    .child(qos_badge(theme, qos_level(message.qos), true))
                                    .child(self.retained_badge(theme, message, cx)),
                            ),
                    ),
            )
            .child(self.payload_card(theme, width, inspection, cx))
            .into_any_element()
    }

    fn retained_badge(
        &self,
        theme: Palette,
        message: &mqtt_monitor::MessageDetail,
        cx: &Context<Self>,
    ) -> AnyElement {
        if !message.retained {
            return div()
                .text_size(px(11.5))
                .text_color(theme.muted)
                .child(tr("Not retained"))
                .into_any_element();
        }
        let success = Hsla::from(theme.success);
        let pin = theme.icon(Glyph::Pin, theme.success).size(px(12.));
        let target = self
            .monitor
            .session
            .as_ref()
            .zip(self.monitor.selected)
            .filter(|_| {
                self.monitor.history_sequence.is_none()
                    && self.monitor.connection() == ConnectionState::Connected
                    && message.payload_size > 0
            });
        let Some((session, id)) = target else {
            return div()
                .flex()
                .items_center()
                .gap_1()
                .px_2()
                .h(px(23.))
                .rounded_full()
                .bg(success.opacity(0.13))
                .border_1()
                .border_color(success.opacity(0.32))
                .text_color(theme.success)
                .text_size(px(11.5))
                .font_weight(FontWeight::SEMIBOLD)
                .child(pin)
                .child("Retained")
                .into_any_element();
        };
        let target = RetainedTarget {
            session: std::sync::Arc::downgrade(session),
            id,
            sequence: message.sequence,
            topic: message.topic.clone(),
        };
        let action = tr("Remove retained value from broker and topic tree");
        Button::new("remove-retained")
            .debug_selector(|| "mqtt-remove-retained".into())
            .custom(
                ButtonCustomVariant::new(cx)
                    .color(success.opacity(0.65))
                    .foreground(success)
                    .hover(success.opacity(0.23))
                    .active(success.opacity(0.33)),
            )
            .with_size(px(23.))
            .rounded_full()
            .border_1()
            .border_color(success.opacity(0.32))
            .px_2()
            .gap_1()
            .text_size(px(11.5))
            .font_weight(FontWeight::SEMIBOLD)
            .child(pin)
            .child("Retained")
            .tooltip(action)
            .accessibility_label(action)
            .on_click(cx.listener(move |view, _, window, cx| {
                if view.preferences.confirm_clear_retained {
                    view.confirm_retained_removal(target.clone(), window, cx);
                } else {
                    view.remove_retained(&target, false, window, cx);
                }
            }))
            .into_any_element()
    }

    fn confirm_retained_removal(
        &self,
        target: RetainedTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let owner = cx.weak_entity();
        let broker = self.preferences.broker().name.clone();
        let skip = std::rc::Rc::new(std::cell::Cell::new(false));
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let owner = owner.clone();
            let target = target.clone();
            let checked = skip.clone();
            let remember = skip.clone();
            dialog
                .confirm()
                .title(tr("Delete retained message?"))
                .description(tr("This clears the stored value on the broker. Subscribers receive an empty message."))
                .child(div().flex().flex_col().gap_1()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(broker.clone()))
                    .child(div().font_family(PAYLOAD_FONT).text_size(px(12.)).child(target.topic.clone())))
                .child(div().debug_selector(|| "mqtt-skip-retained-confirmation".into()).child(
                    Checkbox::new("skip-retained-confirmation")
                        .label(tr("Don’t ask again"))
                        .checked(skip.get())
                        .on_change(move |value, window, _| {
                            checked.set(*value);
                            window.refresh();
                        })
                ))
                .ok_text(tr("Delete"))
                .ok_variant(ButtonVariant::Danger)
                .cancel_text(tr("Cancel"))
                .on_ok(move |_, window, cx| {
                    let _ = owner.update(cx, |view, cx| {
                        view.remove_retained(&target, remember.get(), window, cx);
                    });
                    true
                })
        });
    }

    fn remove_retained(
        &mut self,
        target: &RetainedTarget,
        remember: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let result = if let Some(active) = &self.monitor.session
            && target.session.ptr_eq(&std::sync::Arc::downgrade(active))
            && self.monitor.selected == Some(target.id)
            && self.monitor.history_sequence.is_none()
        {
            active.clear_retained_if_current(target.topic.clone(), target.id, target.sequence)
        } else {
            Ok(false)
        };
        match result {
            Ok(true) => {
                self.traffic.topic_cleared(&target.topic);
                self.clear_dashboard_topic(&target.topic);
                self.reset_message_history();
                self.monitor.select(None);
                self.monitor.restart_outline();
                self.tree_cursor = None;
                self.compact_inspector = false;
                self.tree_focus.focus(window, cx);
                self.sync_open_topic();
                if remember {
                    self.preferences.confirm_clear_retained = false;
                    self.save(cx);
                }
                cx.notify();
            }
            Ok(false) => self.report(
                tr("The connection or message changed. Nothing was cleared.").into(),
                true,
                cx,
            ),
            Err(e) => self.report(e.to_string(), true, cx),
        }
    }

    fn json_preview(&self, json: &crate::monitor::JsonPreview, theme: Palette) -> AnyElement {
        code_preview(
            &json.text(
                self.json_minified,
                self.preferences.json_inline_array_max_items,
            ),
            self.preferences.json_line_numbers && !self.json_minified,
            self.monitor.selected,
            theme,
        )
    }

    fn json_format_button(&self, width: f32, theme: Palette, cx: &mut Context<Self>) -> Button {
        let compact = self.json_minified;
        Button::new("json-format")
            .debug_selector(|| "mqtt-json-format".into())
            .small()
            .ghost()
            .rounded(px(6.))
            .icon(if compact {
                Glyph::ChevronsUpDown
            } else {
                Glyph::ChevronsDownUp
            })
            .when(width >= 445., |b| {
                b.label(if compact {
                    tr("Prettify")
                } else {
                    tr("Minify")
                })
            })
            .tooltip(if compact {
                tr("Prettify JSON")
            } else {
                tr("Minify JSON")
            })
            .text_color(theme.secondary)
            .on_click(cx.listener(|view, _, _, cx| {
                view.json_minified = !view.json_minified;
                cx.notify();
            }))
    }

    fn payload_card(
        &self,
        theme: Palette,
        width: f32,
        inspection: &Inspection,
        cx: &mut Context<Self>,
    ) -> Div {
        let message = &inspection.message;
        let sequence = message.sequence;
        let selected = self.monitor.selected;
        let show_bytes = self.payload_bytes;
        let show_payload = self.payload_open;

        let disclosure = Button::new("payload-disclosure")
            .small()
            .ghost()
            .icon(if show_payload {
                IconName::ChevronDown
            } else {
                IconName::ChevronRight
            })
            .child(theme.icon(Glyph::Code, theme.muted).size(px(14.)))
            .child(caption(theme, "PAYLOAD"))
            .on_click(cx.listener(|view, _, _, cx| {
                view.payload_open = !view.payload_open;
                cx.notify();
            }));
        let mode = segment_group(theme)
            .child(
                segment(theme, ("payload-mode", 0_usize), tr("TEXT"), !show_bytes).on_click(
                    cx.listener(|view, _, _, cx| {
                        view.payload_bytes = false;
                        cx.notify();
                    }),
                ),
            )
            .child(
                segment(theme, ("payload-mode", 1_usize), "BYTES", show_bytes).on_click(
                    cx.listener(|view, _, _, cx| {
                        view.payload_bytes = true;
                        cx.notify();
                    }),
                ),
            );
        let copy = self
            .copy_button(
                "copy-payload",
                &CopyTarget::Payload(sequence),
                tr("Copy full payload"),
                theme,
            )
            .disabled(!message.payload_available)
            .on_click(cx.listener(move |view, _, _, cx| {
                view.copy_payload(selected, sequence, CopyTarget::Payload(sequence), cx)
            }));

        div()
            .min_w_0()
            .when(show_payload && show_bytes, |column| {
                column.flex_1().min_h(px(180.))
            })
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .flex_shrink_0()
                    .child(disclosure)
                    .child(div().flex_1())
                    .when(
                        show_payload && !show_bytes && inspection.json.is_some(),
                        |row| row.child(self.json_format_button(width, theme, cx)),
                    )
                    .child(mode)
                    .child(copy),
            )
            .when(show_payload, |pane| {
                let content = if show_bytes {
                    match &inspection.bytes {
                        Some(bytes) if bytes.is_empty() => {
                            plain_preview(tr("Empty payload"), theme.muted)
                        }
                        Some(bytes) => ByteView {
                            topic: selected.unwrap_or_default(),
                            bytes: bytes.clone(),
                            width,
                            theme,
                        }
                        .into_any_element(),
                        None => plain_preview(tr("Payload released from the buffer."), theme.muted),
                    }
                } else if let Some(json) = inspection.json.as_ref() {
                    self.json_preview(json, theme)
                } else {
                    match message.preview.as_deref() {
                        Some("") => plain_preview(tr("Empty payload"), theme.muted),
                        Some(text) => plain_preview(text, theme.primary),
                        None => plain_preview(tr("Payload released from the buffer."), theme.muted),
                    }
                };
                let hint = if message.payload_available {
                    tr("Text preview limited to 8 KiB. Open Bytes or copy for the full payload.")
                } else {
                    tr("Only a short preview remains. The payload has aged out.")
                };
                pane.child(
                    theme
                        .surface()
                        .bg(theme.input)
                        .min_w_0()
                        .when(show_bytes, |card| card.flex().flex_col().min_h_0())
                        .overflow_hidden()
                        .child(content)
                        .when(
                            !show_bytes && (!message.payload_available || message.truncated),
                            |card| {
                                card.child(
                                    div()
                                        .px_3()
                                        .pb_2()
                                        .text_size(px(11.))
                                        .text_color(theme.muted)
                                        .child(hint),
                                )
                            },
                        ),
                )
            })
    }

    fn message_history(&self, theme: Palette, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let Some(history) = &self.monitor.history else {
            return centered_empty(
                theme,
                IconName::Undo2,
                tr("Loading history…"),
                tr("Fetching messages stored for this topic."),
            )
            .into_any_element();
        };
        if history.entries.is_empty() {
            let (title, description) =
                if history.visible_limit == 0 && self.monitor.detail.is_some() {
                    (
                        tr("History is off"),
                        tr("Enable message history in the subscription settings."),
                    )
                } else {
                    (
                        tr("No history yet"),
                        tr("Messages will appear here as they arrive."),
                    )
                };
            return centered_empty(theme, IconName::Undo2, title, description).into_any_element();
        }
        let entity = cx.entity().downgrade();
        let list = uniform_list(
            (
                "history-list",
                self.monitor.selected.unwrap_or_default() as usize,
            ),
            history.entries.len(),
            move |range, _, app| {
                entity
                    .update(app, |view, cx| {
                        range
                            .filter_map(|index| view.history_row(index, theme, cx))
                            .collect()
                    })
                    .unwrap_or_default()
            },
        )
        .track_scroll(&self.history_scroll);
        let sidebar = width >= 960.;
        let browser = div()
            .flex()
            .flex_col()
            .min_h_0()
            .flex_shrink_0()
            .when(sidebar, |pane| pane.w(px(310.)).h_full())
            .when(!sidebar, |pane| {
                pane.h(gpui_kit::relative(0.38))
                    .min_h(px(100.))
                    .max_h(px(38. + 58. * history.entries.len().min(7) as f32))
            })
            .child(self.history_toolbar(theme, history, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .child(list.size_full())
                    .child(Scrollbar::vertical(&self.history_scroll)),
            );
        div()
            .size_full()
            .flex()
            .px_3()
            .pb_2()
            .overflow_hidden()
            .when(!sidebar, |panel| panel.flex_col())
            .when(sidebar, |panel| panel.gap_3())
            .child(browser)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .child(self.history_reader(
                        theme,
                        if sidebar { width - 346. } else { width - 24. },
                        cx,
                    )),
            )
            .into_any_element()
    }

    fn history_row(&self, index: usize, theme: Palette, cx: &mut Context<Self>) -> Option<Div> {
        let item = self.monitor.history.as_ref()?.entries.get(index)?;
        let selected = self.monitor.selected;
        let message = &item.message;
        let seq = message.sequence;
        let number = message.topic_sequence;
        let pinned = self.comparison.is_pinned(seq);
        let picked = self.comparison.selected() == Some(seq);
        let latest = self
            .monitor
            .detail
            .as_ref()
            .map_or(index == 0, |live| live.message.sequence == seq);
        Some(
            div().pb_1p5().child(
                ListItem::new(("history-message", seq as usize))
                    .debug_selector(|| format!("mqtt-history-message-{seq}"))
                    .accessibility_label(crate::i18n::localized!(
                        "Message {}",
                        "Bericht {}",
                        message.topic_sequence
                    ))
                    .selected(picked)
                    .w_full()
                    .min_w_0()
                    .h(px(52.))
                    .p_0()
                    .rounded(px(9.))
                    .bg(if picked {
                        theme.selected
                    } else {
                        theme.surface
                    })
                    .border_1()
                    .border_color(if picked { theme.accent } else { theme.border })
                    .cursor_pointer()
                    .child(
                        div()
                            .w_full()
                            .h_full()
                            .px_3()
                            .py_1p5()
                            .flex()
                            .items_start()
                            .gap_1p5()
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(if latest { theme.accent } else { theme.muted })
                                    .child(format!("#{number}")),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        div()
                                            .min_w_0()
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .whitespace_nowrap()
                                                    .overflow_hidden()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .text_size(px(11.5))
                                                    .text_color(theme.secondary)
                                                    .child(received_time(message.received_at_ms)),
                                            )
                                            .child(qos_badge(theme, qos_level(message.qos), false))
                                            .when(latest, |row| {
                                                row.child(theme.badge(tr("LATEST"), theme.accent))
                                            }),
                                    )
                                    .child(
                                        div()
                                            // GPUI 0.2.2 can split a UTF-8 scalar during text truncation.
                                            .whitespace_nowrap()
                                            .overflow_hidden()
                                            .font_family(PAYLOAD_FONT)
                                            .text_size(px(11.5))
                                            .child(item.preview.clone().unwrap_or_else(|| {
                                                format_size(message.payload_size)
                                            })),
                                    ),
                            )
                            .child(
                                Button::new(("pin-history", seq as usize))
                                    .debug_selector(|| format!("mqtt-history-pin-{seq}"))
                                    .ghost()
                                    .small()
                                    .icon(Glyph::Pin)
                                    .text_color(if pinned { theme.accent } else { theme.muted })
                                    .when(pinned, |b| b.bg(theme.selected))
                                    .tooltip(if pinned {
                                        tr("Compare with previous message")
                                    } else {
                                        tr("Pin as comparison baseline")
                                    })
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        cx.stop_propagation();
                                        view.pin_history(seq, cx);
                                    })),
                            )
                            .child(
                                self.copy_button(
                                    ("copy-history", seq as usize),
                                    &CopyTarget::History(seq),
                                    tr("Copy payload"),
                                    theme,
                                )
                                .disabled(!item.payload_available)
                                .on_click(cx.listener(
                                    move |view, _, _, cx| {
                                        cx.stop_propagation();
                                        view.copy_payload(
                                            selected,
                                            seq,
                                            CopyTarget::History(seq),
                                            cx,
                                        );
                                    },
                                )),
                            ),
                    )
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.browse_history(seq, cx);
                    })),
            ),
        )
    }

    fn publish_panel(&self, theme: Palette, height: f32, cx: &mut Context<Self>) -> AnyElement {
        div()
            .p(px(10.0))
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .h(px(30.0))
                    .px_2()
                    .flex()
                    .items_center()
                    .gap_1()
                    .rounded(px(8.0))
                    .bg(theme.input)
                    .child(
                        div()
                            .text_color(theme.muted)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("#"),
                    )
                    .child(
                        Input::new(&self.topic_input)
                            .small()
                            .appearance(false)
                            .focus_bordered(false)
                            .min_w_0()
                            .flex_1(),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(caption(theme, "PAYLOAD"))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(self.publish_shortcuts(theme, cx))
                            .child(
                                segment_group(theme).children(
                                    [(false, tr("TEXT")), (true, "JSON")]
                                        .into_iter()
                                        .enumerate()
                                        .map(|(index, (json, title))| {
                                            segment(
                                                theme,
                                                ("publish-format", index),
                                                title,
                                                self.publish_json == json,
                                            )
                                            .on_click(
                                                cx.listener(move |view, _, _, cx| {
                                                    view.set_publish_format(json, cx);
                                                }),
                                            )
                                        }),
                                ),
                            ),
                    ),
            )
            .child(
                div()
                    .rounded(px(8.0))
                    .overflow_hidden()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.input)
                    .h(px((height - 122.0).max(72.0)))
                    .flex()
                    .child(
                        Editor::new(&self.payload_input)
                            .appearance(false)
                            .bordered(false)
                            .size_full()
                            .font_family(PAYLOAD_FONT)
                            .text_size(px(12.0)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(segment_group(theme).children((0_u8..=2).map(|qos| {
                        segment(
                            theme,
                            ("publish-qos", usize::from(qos)),
                            ["Q0", "Q1", "Q2"][usize::from(qos)],
                            self.publish_qos == qos,
                        )
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.publish_qos = qos;
                            cx.notify();
                        }))
                    })))
                    .child(
                        segment(theme, "publish-retain", tr("Retain"), self.publish_retained)
                            .icon(if self.publish_retained {
                                IconName::Check
                            } else {
                                IconName::Minus
                            })
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.publish_retained = !view.publish_retained;
                                cx.notify();
                            })),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("send-publish")
                            .small()
                            .primary()
                            .icon(IconName::ArrowRight)
                            .label(tr("Publish"))
                            .disabled(self.monitor.connection() != ConnectionState::Connected)
                            .on_click(cx.listener(|view, _, _, cx| view.publish(cx))),
                    ),
            )
            .into_any_element()
    }

    fn publish_shortcuts(&self, theme: Palette, cx: &mut Context<Self>) -> Div {
        let view = cx.weak_entity();
        div()
            .flex()
            .items_center()
            .gap_1()
            .child(
                Button::new("publish-shortcuts")
                    .debug_selector(|| "mqtt-publish-shortcuts".into())
                    .small()
                    .ghost()
                    .label(tr("Shortcuts"))
                    .dropdown_caret(true)
                    .dropdown_menu_with_anchor(gpui_kit::Anchor::TopRight, move |menu, _, cx| {
                        let Some(workspace) = view.upgrade() else {
                            return menu;
                        };
                        let mut menu = menu
                            .min_w(px(258.0))
                            .max_w(px(312.0))
                            .max_h(px(320.0))
                            .scrollable(true);
                        let prefs = &workspace.read(cx).preferences;
                        let broker = prefs.active;
                        if prefs.visible_shortcuts().next().is_none() {
                            menu = menu.label(tr("Use the star to save a shortcut"));
                        }
                        for (index, draft) in prefs.visible_shortcuts().enumerate() {
                            let topic = draft.topic.clone();
                            let preview = draft
                                .payload
                                .chars()
                                .take(96)
                                .map(|ch| if ch.is_control() { ' ' } else { ch })
                                .collect::<String>();
                            let qos = draft.qos;
                            let retained = draft.retained;
                            let load_view = view.clone();
                            menu = menu.item(
                                PopupMenuItem::element({
                                    let topic = topic.clone();
                                    move |_, _| {
                                        div()
                                            .debug_selector(|| {
                                                format!("mqtt-publish-shortcut-{index}")
                                            })
                                            .w(px(250.0))
                                            .py_1()
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .min_w_0()
                                                    .flex_1()
                                                    .flex()
                                                    .flex_col()
                                                    .child(
                                                        div()
                                                            .truncate()
                                                            .font_weight(FontWeight::MEDIUM)
                                                            .child(topic.clone()),
                                                    )
                                                    .when(!preview.trim().is_empty(), |row| {
                                                        row.child(
                                                            div()
                                                                .truncate()
                                                                .text_size(px(11.0))
                                                                .text_color(theme.secondary)
                                                                .child(preview.clone()),
                                                        )
                                                    }),
                                            )
                                            .child(qos_badge(theme, qos, false))
                                            .when(retained, |row| {
                                                row.child(
                                                    theme.badge(tr("Retain"), theme.secondary),
                                                )
                                            })
                                    }
                                })
                                .accessibility_label(crate::i18n::localized!(
                                    "Load shortcut for {topic}, QoS {qos}",
                                    "Snelkoppeling laden voor {topic}, QoS {qos}"
                                ))
                                .on_click(move |_, window, cx| {
                                    let _ = load_view.update(cx, |view, cx| {
                                        let draft = view
                                            .preferences
                                            .visible_shortcuts()
                                            .nth(index)
                                            .cloned();
                                        if view.preferences.active == broker
                                            && let Some(draft) = draft
                                        {
                                            view.load_draft(draft, window, cx);
                                        }
                                    });
                                }),
                            );
                        }
                        let manage_view = view.clone();
                        menu.separator().item(
                            PopupMenuItem::new(tr("Manage shortcuts…"))
                                .icon(IconName::Settings2)
                                .on_click(move |_, window, cx| {
                                    let _ = manage_view.update(cx, |view, cx| {
                                        view.section = SettingsSection::Shortcuts;
                                        view.navigate(Page::Settings, window, cx);
                                    });
                                }),
                        )
                    }),
            )
            .child(
                quiet_action("save-shortcut", IconName::Star, tr("Save shortcut"), theme)
                    .debug_selector(|| "mqtt-save-shortcut".into())
                    .on_click(cx.listener(|view, _, window, cx| {
                        let draft = view.draft(cx);
                        let notification = if draft.topic.trim().is_empty() {
                            Notification::info(tr("Enter a topic to save this shortcut."))
                        } else if view.preferences.visible_shortcuts().any(|d| d == &draft) {
                            Notification::info(tr("This shortcut is already saved."))
                        } else {
                            view.preferences.shortcuts.push(draft);
                            view.save(cx);
                            Notification::success(tr("Shortcut added to Publish."))
                        };
                        window.push_notification(notification, cx);
                    })),
            )
    }

    fn copy_button(
        &self,
        id: impl Into<gpui_kit::ElementId>,
        target: &CopyTarget,
        tooltip: &'static str,
        theme: Palette,
    ) -> Button {
        if self.inspector_copy.confirmed.as_ref() == Some(target) {
            quiet_action(id, IconName::Check, tr("Copied"), theme).text_color(theme.success)
        } else {
            quiet_action(id, IconName::Copy, tooltip, theme)
        }
    }

    pub(crate) fn copy_topic_button(
        &self,
        topic: &str,
        theme: Palette,
        cx: &Context<Self>,
    ) -> Button {
        let target = CopyTarget::Topic(topic.to_owned());
        let topic = topic.to_owned();
        self.copy_button("copy-topic", &target, tr("Copy topic path"), theme)
            .with_size(px(20.0))
            .on_click(cx.listener(move |view, _, _, cx| {
                let request = view.inspector_copy.begin();
                view.finish_copy(request, CopyTarget::Topic(topic.clone()), topic.clone(), cx);
            }))
    }

    fn finish_copy(
        &mut self,
        request: u64,
        target: CopyTarget,
        content: String,
        cx: &mut Context<Self>,
    ) {
        cx.write_to_clipboard(ClipboardItem::new_string(content));
        self.inspector_copy.confirmed = Some(target);
        cx.notify();
        cx.spawn(async move |entity, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1500))
                .await;
            let _ = entity.update(cx, |view, cx| {
                if view.inspector_copy.request == request {
                    view.inspector_copy.confirmed = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn copy_payload(
        &mut self,
        id: Option<u32>,
        sequence: u64,
        target: CopyTarget,
        cx: &mut Context<Self>,
    ) {
        let (Some(session), Some(id)) = (self.monitor.session.clone(), id) else {
            return;
        };
        let request = self.inspector_copy.begin();
        cx.notify();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |entity, cx| {
            let source = session.clone();
            let text = executor
                .spawn(async move { source.payload(id, sequence).map(clipboard_text) })
                .await;
            let _ = entity.update(cx, |view, cx| {
                if view.inspector_copy.request != request
                    || !view
                        .monitor
                        .session
                        .as_ref()
                        .is_some_and(|current| std::sync::Arc::ptr_eq(current, &session))
                {
                    return;
                }
                if let Some(text) = text {
                    view.finish_copy(request, target, text, cx);
                } else {
                    view.report(
                        tr("This payload has aged out of the buffer.").into(),
                        true,
                        cx,
                    );
                }
            });
        })
        .detach();
    }
}

fn code_preview(
    text: &str,
    show_line_numbers: bool,
    selected: Option<u32>,
    theme: Palette,
) -> AnyElement {
    let code = json_text(text, theme).into_any_element();
    let namespace = ("json-preview", selected.unwrap_or(0) as usize);
    div()
        .id(namespace)
        .flex()
        .w_full()
        .min_w_0()
        .font_family(PAYLOAD_FONT)
        .text_size(px(12.0))
        .line_height(px(18.0))
        .whitespace_nowrap()
        .when(show_line_numbers, |row| {
            row.child(
                div()
                    .flex_shrink_0()
                    .w(px(37.0))
                    .px_2()
                    .py_2()
                    .text_right()
                    .text_color(theme.muted)
                    .bg(theme.pane)
                    .border_r_1()
                    .border_color(theme.border)
                    .child(line_numbers(text)),
            )
        })
        .child(CodeScroll { code })
        .into_any_element()
}

#[derive(IntoElement)]
struct CodeScroll {
    code: AnyElement,
}

impl gpui_kit::RenderOnce for CodeScroll {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let scroll = window.use_keyed_state("payload-scroll", cx, |_, _| ScrollHandle::new());
        let scroll = scroll.read(cx);
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .id("payload-code-view")
                    .w_full()
                    .flex()
                    .overflow_x_scroll()
                    .track_scroll(scroll)
                    .child(div().flex_shrink_0().px_2p5().py_2().child(self.code)),
            )
            .horizontal_scrollbar(scroll)
    }
}

fn plain_preview(text: &str, color: gpui_kit::Rgba) -> AnyElement {
    div()
        .p_2p5()
        .min_w_0()
        .font_family(PAYLOAD_FONT)
        .text_size(px(12.0))
        .line_height(px(18.0))
        .text_color(color)
        .cursor_text()
        .child(SelectableText::new("payload-plain", text.to_owned()))
        .into_any_element()
}

fn clipboard_text(bytes: Vec<u8>) -> String {
    let binary = match String::from_utf8(bytes) {
        Ok(text) if !text.contains('\0') => return text,
        Ok(text) => text.into_bytes(),
        Err(error) => error.into_bytes(),
    };
    hex_string(&binary)
}

fn hex_string(binary: &[u8]) -> String {
    const HEX: &[u8] = b"0123456789ABCDEF";
    let mut text = String::with_capacity(binary.len() * 3);
    for (index, &byte) in binary.iter().enumerate() {
        if index != 0 {
            text.push(' ');
        }
        text.push(char::from(HEX[usize::from(byte >> 4)]));
        text.push(char::from(HEX[usize::from(byte & 15)]));
    }
    text
}

fn topic_level(topic: &str, index: usize) -> Option<(usize, &str)> {
    let tail = topic.get(index..)?;
    if tail.is_empty() || tail.starts_with('/') {
        return None;
    }
    let start = topic[..index].rfind('/').map_or(0, |i| i + 1);
    let end = index + tail.find('/').unwrap_or(tail.len());
    Some((start, &topic[start..end]))
}

impl Workspace {
    pub(crate) fn topic_card(
        &self,
        cx: &Context<Self>,
        theme: Palette,
        topic: &str,
        actions: Div,
    ) -> Div {
        let title = topic
            .rsplit('/')
            .next()
            .filter(|part| !part.is_empty())
            .unwrap_or(topic);
        let (copied, feedback) = match &self.inspector_copy.confirmed {
            Some(CopyTarget::Level(path, start, position)) if path == topic => {
                (Some(*start), Some(*position))
            }
            _ => (None, None),
        };
        let leaf = title.to_owned();
        let path = topic.to_owned();
        let offset = topic.len() - title.len();
        theme
            .surface()
            .w_full()
            .min_w_0()
            .flex_shrink_0()
            .p_3()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .size(px(26.))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(7.))
                            .bg(theme.selected)
                            .child(theme.icon(Glyph::Hash, theme.accent).size(px(15.))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .when(!title.contains('/'), |d| {
                                d.cursor_pointer()
                                    .hover(|style| style.text_color(theme.accent))
                            })
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(16.))
                            .id("copy-topic-leaf")
                            .when(copied == Some(offset), |d| d.text_color(theme.accent))
                            .on_click(cx.listener(
                                move |view, event: &gpui_kit::ClickEvent, window, cx| {
                                    if leaf.contains('/') || !level_click(event, window, cx) {
                                        return;
                                    }
                                    let request = view.inspector_copy.begin();
                                    view.finish_copy(
                                        request,
                                        CopyTarget::Level(path.clone(), offset, event.position()),
                                        leaf.clone(),
                                        cx,
                                    );
                                },
                            ))
                            .child(SelectableText::new("topic-title", title.to_owned())),
                    )
                    .child(actions.flex_shrink_0()),
            )
            .when(title != topic, |card| {
                // SelectableText owns its private layout. Measure the same run in the
                // same bounds for UTF-8 hit testing without splitting the selection.
                let path: SharedString = topic.to_owned().into();
                let measure = gpui_kit::StyledText::new(path.clone());
                let layout = measure.layout().clone();
                let hover_layout = layout.clone();
                let hover_path = path.clone();
                let hovered = self.inspector_copy.hovered_level;
                let mut marks = Vec::new();
                let mut start = 0;
                for level in topic.split('/') {
                    let end = start + level.len();
                    if !level.is_empty() && hovered.or(copied) == Some(start) {
                        marks.push((
                            start..end,
                            gpui_kit::HighlightStyle {
                                color: Some(theme.accent.into()),
                                ..Default::default()
                            },
                        ));
                    }
                    if end < topic.len() {
                        marks.push((
                            end..end + 1,
                            gpui_kit::HighlightStyle {
                                color: Some(theme.accent.into()),
                                ..Default::default()
                            },
                        ));
                    }
                    start = end + 1;
                }
                card.child(
                    div()
                        .id("inspected-topic-path")
                        .debug_selector(|| "mqtt-topic-path".into())
                        .relative()
                        .map(|d| {
                            if hovered.is_some() {
                                d.cursor_pointer()
                            } else {
                                d.cursor_text()
                            }
                        })
                        .on_mouse_move(cx.listener(
                            move |view, event: &gpui_kit::MouseMoveEvent, _, cx| {
                                let next = if event.pressed_button.is_none() {
                                    hover_layout
                                        .index_for_position(event.position)
                                        .ok()
                                        .and_then(|i| topic_level(&hover_path, i))
                                        .map(|(start, _)| start)
                                } else {
                                    None
                                };
                                if view.inspector_copy.hovered_level != next {
                                    view.inspector_copy.hovered_level = next;
                                    cx.notify();
                                }
                            },
                        ))
                        .on_hover(cx.listener(|view, over: &bool, _, cx| {
                            if !over && view.inspector_copy.hovered_level.take().is_some() {
                                cx.notify();
                            }
                        }))
                        .font_family(PAYLOAD_FONT)
                        .text_size(px(12.))
                        .line_height(px(18.))
                        .text_color(theme.secondary)
                        .child(div().absolute().inset_0().opacity(0.).child(measure))
                        .child(SelectableText::new("topic-path", path.clone()).highlights(marks))
                        .when(copied.is_none(), |d| {
                            d.tooltip(|window, cx| {
                                Tooltip::new(tr("Click a level to copy it. Drag to select text."))
                                    .build(window, cx)
                            })
                        })
                        .on_click(cx.listener(
                            move |view, event: &gpui_kit::ClickEvent, window, cx| {
                                if !level_click(event, window, cx) {
                                    return;
                                }
                                if let Ok(index) = layout.index_for_position(event.position())
                                    && let Some((start, level)) = topic_level(&path, index)
                                {
                                    let request = view.inspector_copy.begin();
                                    view.finish_copy(
                                        request,
                                        CopyTarget::Level(
                                            path.to_string(),
                                            start,
                                            event.position(),
                                        ),
                                        level.to_owned(),
                                        cx,
                                    );
                                }
                            },
                        )),
                )
            })
            .when_some(feedback, |card, position| {
                let badge = div()
                    .debug_selector(|| "topic-level-copied".into())
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .py_1()
                    .bg(theme.surface)
                    .border_1()
                    .border_color(theme.border)
                    .rounded(px(7.))
                    .shadow_sm()
                    .text_size(px(12.))
                    .text_color(theme.primary)
                    .child(theme.icon(IconName::Check, theme.success).size(px(14.)))
                    .child(tr("Copied"));
                card.child(gpui_kit::deferred(
                    gpui_kit::anchored()
                        .anchor(gpui_kit::Anchor::BottomCenter)
                        .position(position)
                        .offset(gpui_kit::point(px(0.), px(-16.)))
                        .snap_to_window_with_margin(px(6.))
                        .child(badge),
                ))
            })
    }
}

fn level_click(event: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App) -> bool {
    if let gpui_kit::ClickEvent::Mouse(mouse) = event
        && (mouse.down.position - mouse.up.position).magnitude() > 3.0
    {
        return false;
    }
    event.click_count() == 1
        && !gpui_kit::base::TextSelection::has_selection(window, cx)
        && gpui_kit::base::TextSelection::is_selectable_at(event.position(), window, cx)
}

#[test]
fn topic_levels_use_byte_offsets_and_respect_empty_levels() {
    let path = "/é//设备/00123/";
    assert_eq!(topic_level(path, 1), Some((1, "é")));
    assert_eq!(topic_level(path, 4), None);
    assert_eq!(topic_level(path, 8), Some((5, "设备")));
    assert_eq!(topic_level(path, 14), Some((12, "00123")));
    assert_eq!(topic_level(path, path.len()), None);
}

fn separator(theme: Palette) -> Div {
    div().w(px(1.)).h(px(30.)).bg(theme.border)
}

fn metric(theme: Palette, icon: Glyph, label: &'static str, value: impl Into<SharedString>) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .px_2p5()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .flex()
                .items_center()
                .gap_1p5()
                .text_size(px(11.))
                .text_color(theme.secondary)
                .child(theme.icon(icon, theme.muted).size(px(13.)))
                .child(label),
        )
        .child(
            div()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.primary)
                .child(value.into()),
        )
}

fn qos_badge(theme: Palette, qos: u8, description: bool) -> Div {
    let (label, help, color) = match qos {
        1 => ("Q1", tr("At least once"), theme.accent),
        2 => ("Q2", tr("Exactly once"), theme.accent),
        _ => ("Q0", tr("At most once"), theme.muted),
    };
    div()
        .flex()
        .items_center()
        .gap_1()
        .flex_shrink_0()
        .child(theme.badge(label, color))
        .when(description, |row| {
            row.child(
                div()
                    .text_color(theme.muted)
                    .text_size(px(11.5))
                    .child(help),
            )
        })
}

fn quiet_action(
    id: impl Into<gpui_kit::ElementId>,
    icon: IconName,
    tooltip: &'static str,
    theme: Palette,
) -> Button {
    Button::new(id)
        .ghost()
        .small()
        .icon(icon)
        .tooltip(tooltip)
        .text_color(theme.muted)
}

fn caption(theme: Palette, label: &'static str) -> Div {
    div()
        .text_color(theme.muted)
        .font_weight(FontWeight::BOLD)
        .text_size(px(10.5))
        .child(label)
}

fn segment_group(theme: Palette) -> Div {
    div()
        .flex()
        .items_center()
        .p(px(3.))
        .gap(px(2.))
        .bg(theme.control)
        .rounded(px(8.))
}

fn segment(
    theme: Palette,
    id: impl Into<gpui_kit::ElementId>,
    label: &'static str,
    selected: bool,
) -> Button {
    segment_button(theme, id, label, selected).child(
        div()
            .text_size(px(10.5))
            .font_weight(FontWeight::BOLD)
            .child(label),
    )
}

fn segment_button(
    theme: Palette,
    id: impl Into<gpui_kit::ElementId>,
    label: &'static str,
    selected: bool,
) -> Button {
    Button::new(id)
        .small()
        .ghost()
        .accessibility_label(label)
        .rounded(px(5.))
        .h(px(21.))
        .px_2()
        .text_color(theme.secondary)
        .when(selected, |b| {
            b.primary()
                .bg(theme.accent_fill)
                .text_color(theme.on_accent)
        })
        .toggled(selected)
        .debug_selector(|| format!("mqtt-segment-{label}"))
}

fn tab(
    id: &'static str,
    label: &'static str,
    icon: impl Into<Icon>,
    selected: bool,
    theme: Palette,
) -> Button {
    segment_button(theme, id, label, selected)
        .child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(label),
        )
        .icon(icon)
        .h(px(26.))
}

fn centered_empty(theme: Palette, icon: IconName, title: &'static str, text: &'static str) -> Div {
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .child(empty(theme, icon, title, text))
}

fn format_size(value: u64) -> String {
    if value >= 1_048_576 {
        format!("{:.1} MiB", value as f64 / 1_048_576.0)
    } else if value >= 1024 {
        format!("{:.1} KiB", value as f64 / 1024.0)
    } else {
        format!("{value} B")
    }
}

fn received_time(received_at_ms: u64) -> String {
    let Some(utc) = DateTime::<Utc>::from_timestamp_millis(received_at_ms as i64) else {
        return "—".into();
    };
    let local = utc.with_timezone(&Local);
    if local.date_naive() == Local::now().date_naive() {
        crate::i18n::localized!("Today at {}", "Vandaag om {}", local.format("%H:%M:%S%.3f"))
    } else {
        local.format("%d %b %Y · %H:%M:%S%.3f").to_string()
    }
}

fn format_rate(interval: Option<u64>) -> SharedString {
    match interval {
        None => "—".into(),
        Some(0) => tr("≥1,000 msgs/s").into(),
        Some(ms @ 1..=999) => {
            crate::i18n::localized!("{:.1} msgs/s", "{:.1} ber./s", 1000.0 / ms as f64).into()
        }
        Some(ms) => {
            crate::i18n::localized!("1 msg / {:.1} s", "1 ber. / {:.1} s", ms as f64 / 1000.0)
                .into()
        }
    }
}

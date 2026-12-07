use std::time::Instant;

use chrono::{DateTime, Local, Utc};
use gpui::{
    AnyElement, ClipboardItem, Context, Div, FontWeight, Hsla, MouseButton, MouseDownEvent,
    SharedString, Stateful, Window, div, prelude::*, px, uniform_list,
};
use gpui_component::{
    Disableable, IconName, PixelsExt, Sizable,
    button::{Button, ButtonVariants},
    input::Input,
    tooltip::Tooltip,
};
use mqtt_monitor::ConnectionState;

use crate::inspector_payload::{BYTE_PREVIEW_LIMIT, json_text};
use crate::panel_motion::{Panel, PanelResize};
use crate::preferences::{ChartSource, PublishDraft, qos_level};
use crate::settings::SettingsSection;
use crate::theme::Palette;
use crate::workspace::{Page, Workspace};
use crate::workspace_view::empty;

const PANEL_HEADER_HEIGHT: f32 = 40.0;
const PANEL_DIVIDER_HEIGHT: f32 = 8.0;

impl Workspace {
    pub fn inspector(
        &self,
        theme: Palette,
        height: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (weights, moving) = self.panels.sample(Instant::now());
        if moving {
            window.request_animation_frame();
        }
        let dividers = Panel::ALL
            .iter()
            .filter(|&&panel| self.panels.is_open(panel))
            .count()
            .saturating_sub(1);
        let body_space = (height
            - PANEL_HEADER_HEIGHT * Panel::ALL.len() as f32
            - PANEL_DIVIDER_HEIGHT * dividers as f32)
            .max(0.0);

        div()
            .size_full()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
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
                let icon = match panel {
                    Panel::Detail => IconName::Info,
                    Panel::History => IconName::Undo2,
                    Panel::Publish => IconName::ArrowRight,
                    Panel::Shortcuts => IconName::Asterisk,
                };
                let symbol_color = if open { theme.accent } else { theme.muted };
                div()
                    .flex_shrink_0()
                    .when_some(preceding, |section, before| {
                        section.child(
                            div()
                                .id(("panel-divider", panel.index()))
                                .relative()
                                .h(px(PANEL_DIVIDER_HEIGHT))
                                .cursor(gpui::CursorStyle::ResizeUpDown)
                                .flex()
                                .justify_center()
                                .items_center()
                                .child(
                                    div()
                                        .absolute()
                                        .left_0()
                                        .right_0()
                                        .h(px(0.5))
                                        .bg(theme.border),
                                )
                                .child(div().w(px(40.0)).h(px(3.0)).rounded_full().bg(theme.border))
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
                        )
                    })
                    .child(
                        div()
                            .id(("panel", panel.index()))
                            .h(px(PANEL_HEADER_HEIGHT))
                            .px_4()
                            .flex()
                            .items_center()
                            .gap(px(9.0))
                            .bg(theme.surface)
                            .border_b_1()
                            .border_color(theme.border)
                            .cursor_pointer()
                            .hover(|style| style.bg(theme.control))
                            .child(
                                div()
                                    .size(px(24.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(8.0))
                                    .bg(if open {
                                        Hsla::from(theme.accent).opacity(0.14)
                                    } else {
                                        theme.input.into()
                                    })
                                    .child(theme.icon(icon, symbol_color).size(px(13.0))),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(theme.secondary)
                                    .text_size(px(11.5))
                                    .child(panel.name().to_ascii_uppercase()),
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
                            .on_click(
                                cx.listener(move |view, _, _, cx| view.toggle_panel(panel, cx)),
                            ),
                    )
                    .when(body_height > 0.5, |section| {
                        let body = match panel {
                            Panel::History => self.message_history(theme, cx),
                            Panel::Detail => self.message_detail(theme, cx),
                            Panel::Publish => self.publish_panel(theme, body_height, cx),
                            Panel::Shortcuts => self.shortcut_panel(theme, cx),
                        };
                        section.child(
                            div()
                                .id(("panel-scroll", panel.index()))
                                .h(px(body_height))
                                .w_full()
                                .when(panel != Panel::History, |body| body.overflow_y_scroll())
                                .child(body),
                        )
                    })
            }))
            .into_any_element()
    }

    fn message_detail(&self, theme: Palette, cx: &mut Context<Self>) -> AnyElement {
        let Some(inspection) = self
            .monitor
            .historical
            .as_ref()
            .or(self.monitor.detail.as_ref())
        else {
            return if let Some(path) = self.monitor.selected_path.as_ref() {
                let copy_path = path.clone();
                div()
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        topic_card(theme, path.clone())
                            .when_some(
                                self.monitor.live_metrics_for_selection(),
                                |card, metrics| {
                                    card.child(theme.badge(
                                        format!("{} topics", metrics.topics),
                                        theme.secondary,
                                    ))
                                },
                            )
                            .child(
                                quiet_action(
                                    "copy-branch",
                                    IconName::Copy,
                                    "Copy topic path",
                                    theme,
                                )
                                .on_click(move |_, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        copy_path.clone(),
                                    ))
                                }),
                            ),
                    )
                    .child(empty(
                        theme,
                        IconName::Inspector,
                        "Topic branch",
                        "Select a child topic to view its payload.",
                    ))
                    .into_any_element()
            } else {
                centered_empty(
                    theme,
                    IconName::Inspector,
                    "Select a topic to inspect",
                    "Choose a topic from the tree to view message details.",
                )
                .into_any_element()
            };
        };
        let message = &inspection.message;
        let copy_topic = message.topic.clone();
        let publish_topic = message.topic.clone();
        let sequence = message.sequence;
        let selected = self.monitor.selected;
        let pin_source = ChartSource {
            topic: message.topic.clone(),
            pointer: inspection
                .numeric_fields
                .first()
                .map_or_else(String::new, |field| field.pointer.clone()),
            ..ChartSource::default()
        };
        let show_bytes = self.payload_bytes;
        let preview = if show_bytes {
            inspection.bytes.as_deref()
        } else {
            inspection.pretty.as_deref().or(message.preview.as_deref())
        };
        let preview_was_clipped = if show_bytes {
            message.payload_size > BYTE_PREVIEW_LIMIT as u64
        } else {
            message.truncated
        };
        let show_payload = self.payload_open;
        div()
            .p_4()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_4()
            .when(self.monitor.historical.is_some(), |pane| {
                pane.child(
                    div().flex().justify_between().items_center()
                        .child(theme.badge(format!("Message #{sequence}"), theme.accent))
                        .child(Button::new("show-latest").small().ghost().label("Show Latest").on_click(
                            cx.listener(|view, _, _, cx| {
                                view.monitor.select_history(None);
                                cx.notify();
                            }),
                        )),
                )
            })
            .child(
                topic_card(theme, message.topic.clone())
                    .child(quiet_action("copy-topic", IconName::Copy, "Copy topic", theme).with_size(px(20.0)).on_click(
                        move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(copy_topic.clone())),
                    ))
                    .child(quiet_action("draft-topic", IconName::ArrowRight, "Use topic in Publish", theme).with_size(px(20.0)).on_click(
                        cx.listener(move |view, _, window, cx| {
                            view.topic_input.update(cx, |input, cx| input.set_value(publish_topic.clone(), window, cx));
                            view.show_panel(Panel::Publish, true, cx);
                        }),
                    ))
                    .child(quiet_action("pin-topic", IconName::LayoutDashboard, "Add to Dashboard", theme)
                        .with_size(px(20.0))
                        .disabled(inspection.numeric_fields.is_empty())
                        .on_click(cx.listener(move |view, _, window, cx| {
                            view.navigate(Page::Dashboard, window, cx);
                            view.edit_chart(None, Some(pin_source.clone()), window, cx);
                        })),
                    ),
            )
            .child(
                theme.surface().w_full().overflow_hidden().flex().flex_col()
                    .child(property(theme, IconName::ArrowDown, "QoS", qos_badge(theme, qos_level(message.qos), true)))
                    .child(property(theme, IconName::Asterisk, "Retained", if message.retained { "Yes" } else { "No" }))
                    .child(property(theme, IconName::Calendar, "Received", received_time(message.received_at_ms)))
                    .child(property(theme, IconName::Dash, "Size", format_size(message.payload_size)))
                    .when_some(inspection.stats.as_ref(), |card, stats| {
                        card.child(property(theme, IconName::Frame, "Messages",
                            div().text_color(theme.accent).font_weight(FontWeight::SEMIBOLD).child(format!("#{}", stats.count)),
                        ))
                        .child(property(theme, IconName::ChartPie, "Rate", format_rate(stats.average_interval_ms)))
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_1()
                    .child(
                        div()
                            .id("payload-disclosure")
                            .flex()
                            .items_center()
                            .gap(px(5.0))
                            .cursor_pointer()
                            .child(theme.icon(if show_payload { IconName::ChevronDown } else { IconName::ChevronRight }, theme.muted).size(px(13.0)))
                            .child(theme.icon(IconName::SquareTerminal, theme.muted).size(px(13.0)))
                            .child(caption(theme, "PAYLOAD"))
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.payload_open = !view.payload_open;
                                cx.notify();
                            })),
                    )
                    .child(
                        segment_group(theme)
                            .child(segment(("payload-mode", 0_usize), "TEXT", !show_bytes, theme).on_click(
                                cx.listener(|view, _, _, cx| { view.payload_bytes = false; cx.notify(); })
                            ))
                            .child(segment(("payload-mode", 1_usize), "BYTES", show_bytes, theme).on_click(
                                cx.listener(|view, _, _, cx| { view.payload_bytes = true; cx.notify(); })
                            )),
                    ),
            )
            .when(show_payload, |pane| {
                pane.child(
                    theme.surface().p_3().flex().flex_col().gap_1().min_w_0()
                        .child(
                            div().flex().items_start().gap_2()
                                .child(
                                    div().flex_1().min_w_0().text_size(px(12.0)).line_height(px(19.0))
                                        .font_family("Menlo")
                                        .child(match preview {
                                            Some("") => div().text_color(theme.muted).child("Empty payload").into_any_element(),
                                            Some(text) if !show_bytes && inspection.pretty.is_some() => json_text(text, theme).into_any_element(),
                                            Some(text) => div().child(text.to_owned()).into_any_element(),
                                            None => div().text_color(theme.muted).child("Payload released from the buffer.").into_any_element(),
                                        }),
                                )
                                .child(quiet_action("copy-payload", IconName::Copy, "Copy full payload", theme)
                                    .disabled(message.preview.is_none())
                                    .on_click(cx.listener(move |view, _, _, cx| view.copy_payload(selected, sequence, cx)))),
                        )
                        .when(preview_was_clipped, |box_| {
                            box_.child(div().text_size(px(11.0)).text_color(theme.muted).child(if show_bytes {
                                format!("First {BYTE_PREVIEW_LIMIT} bytes. Copy for the full payload.")
                            } else {
                                "Preview limited to 8 KiB. Copy for the full payload.".to_owned()
                            }))
                        }),
                )
            })
            .into_any_element()
    }

    fn message_history(&self, theme: Palette, cx: &mut Context<Self>) -> AnyElement {
        let Some(history) = &self.monitor.history else {
            return centered_empty(
                theme,
                IconName::Undo2,
                "Message history",
                "Select a topic to view its previous messages.",
            )
            .into_any_element();
        };
        if history.entries.is_empty() {
            return centered_empty(
                theme,
                IconName::Undo2,
                "No history yet",
                "Messages will appear here as they arrive.",
            )
            .into_any_element();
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
        );
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .h(px(34.0))
                    .flex_shrink_0()
                    .px_3()
                    .flex()
                    .items_center()
                    .gap_2()
                    .bg(Hsla::from(theme.success).opacity(0.06))
                    .border_b_1()
                    .border_color(theme.border)
                    .child(theme.icon(IconName::Undo2, theme.success).size(px(13.0)))
                    .child(
                        div()
                            .flex_1()
                            .text_color(theme.secondary)
                            .child(format!("{} stored", history.entries.len())),
                    )
                    .child(theme.badge("Showing up to 100", theme.success)),
            )
            .child(list.flex_1().min_h_0().w_full())
            .into_any_element()
    }

    fn history_row(
        &self,
        index: usize,
        theme: Palette,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let item = self.monitor.history.as_ref()?.entries.get(index)?;
        let selected = self.monitor.selected;
        let message = &item.message;
        let seq = message.sequence;
        let latest = index == 0;
        Some(
            div()
                .id(("history-message", seq as usize))
                .w_full()
                .min_w_0()
                .px_3()
                .h(px(52.0))
                .py_2()
                .flex()
                .items_start()
                .gap_2()
                .border_b_1()
                .border_color(theme.border)
                .cursor_pointer()
                .bg(if self.monitor.history_sequence == Some(seq) {
                    theme.selected
                } else {
                    theme.background
                })
                .hover(|style| style.bg(theme.control))
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if latest { theme.accent } else { theme.muted })
                        .child(format!("#{seq}")),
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
                                .when(latest, |row| row.child(theme.badge("LATEST", theme.accent))),
                        )
                        .child(
                            div()
                                // GPUI 0.2.2 can split a UTF-8 scalar during text truncation.
                                .whitespace_nowrap()
                                .overflow_hidden()
                                .text_size(px(12.0))
                                .child(
                                    item.preview
                                        .clone()
                                        .unwrap_or_else(|| format_size(message.payload_size)),
                                ),
                        ),
                )
                .child(
                    quiet_action(
                        ("copy-history", seq as usize),
                        IconName::Copy,
                        "Copy payload",
                        theme,
                    )
                    .disabled(item.preview.is_none())
                    .on_click(cx.listener(move |view, _, _, cx| {
                        cx.stop_propagation();
                        view.copy_payload(selected, seq, cx);
                    })),
                )
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.monitor.select_history((!latest).then_some(seq));
                    view.show_panel(Panel::Detail, true, cx);
                })),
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
                        segment_group(theme).children(
                            [(false, "TEXT"), (true, "JSON")]
                                .into_iter()
                                .enumerate()
                                .map(|(index, (json, title))| {
                                    segment(
                                        ("publish-format", index),
                                        title,
                                        self.publish_json == json,
                                        theme,
                                    )
                                    .on_click(cx.listener(
                                        move |view, _, _, cx| {
                                            view.set_publish_format(json, cx);
                                        },
                                    ))
                                }),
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
                        Input::new(&self.payload_input)
                            .appearance(false)
                            .focus_bordered(false)
                            .size_full()
                            .font_family("Menlo")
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
                            ("publish-qos", usize::from(qos)),
                            ["Q0", "Q1", "Q2"][usize::from(qos)],
                            self.publish_qos == qos,
                            theme,
                        )
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.publish_qos = qos;
                            cx.notify();
                        }))
                    })))
                    .child(segment_group(theme).child(
                        segment("publish-retain", "Retain", self.publish_retained, theme).on_click(
                            cx.listener(|view, _, _, cx| {
                                view.publish_retained = !view.publish_retained;
                                cx.notify();
                            }),
                        ),
                    ))
                    .child(div().flex_1())
                    .child(
                        quiet_action("save-shortcut", IconName::Star, "Save Shortcut", theme)
                            .on_click(cx.listener(|view, _, _, cx| {
                                let draft = view.draft(cx);
                                if !draft.topic.is_empty()
                                    && !view.preferences.shortcuts.contains(&draft)
                                {
                                    view.preferences.shortcuts.push(draft);
                                    view.save(cx);
                                }
                            })),
                    )
                    .child(
                        Button::new("send-publish")
                            .small()
                            .primary()
                            .icon(IconName::ArrowRight)
                            .label("Publish")
                            .disabled(self.monitor.connection() != ConnectionState::Connected)
                            .on_click(cx.listener(|view, _, _, cx| view.publish(cx))),
                    ),
            )
            .into_any_element()
    }

    fn shortcut_panel(&self, theme: Palette, cx: &mut Context<Self>) -> AnyElement {
        let shortcuts = &self.preferences.shortcuts;
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("shortcut-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_2()
                    .when(shortcuts.is_empty(), |pane| {
                        pane.child(empty(
                            theme,
                            IconName::Asterisk,
                            "No shortcuts available",
                            "Add shortcuts in Settings.",
                        ))
                    })
                    .children(shortcuts.iter().enumerate().map(|(index, draft)| {
                        let value: PublishDraft = draft.clone();
                        theme
                            .surface()
                            .id(("shortcut", index))
                            .w_full()
                            .mb_2()
                            .px_3()
                            .py_2()
                            .flex()
                            .items_center()
                            .gap_2()
                            .cursor_pointer()
                            .hover(|style| style.bg(theme.control))
                            .child(div().h(px(24.0)).w(px(3.0)).rounded_full().bg(theme.accent))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .line_clamp(1)
                                            .text_ellipsis()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(draft.topic.clone()),
                                    )
                                    .child(
                                        div()
                                            .line_clamp(1)
                                            .text_ellipsis()
                                            .text_size(px(11.0))
                                            .text_color(theme.muted)
                                            .child(
                                                draft.payload.chars().take(112).collect::<String>(),
                                            ),
                                    ),
                            )
                            .child(qos_badge(theme, draft.qos, false))
                            .on_click(cx.listener(move |view, _, window, cx| {
                                view.load_draft(value.clone(), window, cx)
                            }))
                    })),
            )
            .child(
                div()
                    .h(px(34.0))
                    .border_t_1()
                    .border_color(theme.border)
                    .flex_shrink_0()
                    .flex()
                    .justify_center()
                    .items_center()
                    .child(
                        Button::new("manage-shortcuts")
                            .ghost()
                            .small()
                            .icon(IconName::Settings2)
                            .label("Manage Shortcuts")
                            .text_color(theme.muted)
                            .on_click(cx.listener(|view, _, window, cx| {
                                view.section = SettingsSection::Shortcuts;
                                view.navigate(Page::Settings, window, cx);
                            })),
                    ),
            )
            .into_any_element()
    }
    fn copy_payload(&mut self, id: Option<u32>, sequence: u64, cx: &mut Context<Self>) {
        let (Some(session), Some(id)) = (self.monitor.session.clone(), id) else {
            return;
        };
        let executor = cx.background_executor().clone();
        cx.spawn(async move |entity, cx| {
            let source = session.clone();
            let text = executor
                .spawn(async move { source.payload(id, sequence).map(clipboard_text) })
                .await;
            let _ = entity.update(cx, |view, cx| {
                if !view
                    .monitor
                    .session
                    .as_ref()
                    .is_some_and(|current| std::sync::Arc::ptr_eq(current, &session))
                {
                    return;
                }
                if let Some(text) = text {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                } else {
                    view.report("This payload has aged out of the buffer.".into(), true, cx);
                }
            });
        })
        .detach();
    }
}

fn clipboard_text(bytes: Vec<u8>) -> String {
    let binary = match String::from_utf8(bytes) {
        Ok(text) if !text.contains('\0') => return text,
        Ok(text) => text.into_bytes(),
        Err(error) => error.into_bytes(),
    };
    const HEX: &[u8] = b"0123456789ABCDEF";
    let mut text = String::with_capacity(binary.len() * 3);
    for (index, byte) in binary.into_iter().enumerate() {
        if index != 0 {
            text.push(' ');
        }
        text.push(char::from(HEX[usize::from(byte >> 4)]));
        text.push(char::from(HEX[usize::from(byte & 15)]));
    }
    text
}

fn topic_card(theme: Palette, topic: String) -> Div {
    let topic = SharedString::from(topic);
    let tooltip = topic.clone();
    div()
        .h(px(46.0))
        .px_3()
        .w_full()
        .min_w_0()
        .flex()
        .gap_1()
        .items_center()
        .rounded(px(8.0))
        .border_1()
        .border_color(Hsla::from(theme.accent).opacity(0.19))
        .bg(Hsla::from(theme.accent).opacity(0.055))
        .child(
            div()
                .text_color(theme.accent)
                .font_weight(FontWeight::SEMIBOLD)
                .child("#"),
        )
        .child(
            div()
                .id("inspected-topic-path")
                .pl_1()
                .flex_1()
                .min_w_0()
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(12.5))
                .line_height(px(16.0))
                .truncate()
                .child(topic)
                .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx)),
        )
}

fn property(theme: Palette, icon: IconName, label: &'static str, value: impl IntoElement) -> Div {
    div()
        .relative()
        .w_full()
        .min_w_0()
        .h(px(35.0))
        .px_3()
        .flex()
        .items_center()
        .gap_2()
        .child(
            div()
                .w(px(15.0))
                .flex_shrink_0()
                .child(theme.icon(icon, theme.muted).size(px(12.0))),
        )
        .child(
            div()
                .w(px(62.0))
                .flex_shrink_0()
                .text_color(theme.muted)
                .font_weight(FontWeight::MEDIUM)
                .text_size(px(12.0))
                .child(label),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_color(theme.secondary)
                .truncate()
                .text_size(px(12.0))
                .child(value),
        )
        .child(
            div()
                .absolute()
                .left(px(35.0))
                .right_0()
                .bottom_0()
                .h(px(0.5))
                .bg(theme.border),
        )
}

fn qos_badge(theme: Palette, qos: u8, description: bool) -> Div {
    let (label, help, color) = match qos {
        1 => ("Q1", "At least once", theme.accent),
        2 => ("Q2", "Exactly once", theme.accent),
        _ => ("Q0", "At most once", theme.muted),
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
    id: impl Into<gpui::ElementId>,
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
        .gap(px(1.0))
        .p(px(2.0))
        .rounded(px(6.0))
        .bg(theme.input)
}

fn segment(
    id: impl Into<gpui::ElementId>,
    label: &'static str,
    selected: bool,
    theme: Palette,
) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .px(px(7.0))
        .h(px(21.0))
        .flex()
        .items_center()
        .rounded(px(4.0))
        .cursor_pointer()
        .font_weight(FontWeight::BOLD)
        .text_size(px(10.0))
        .bg(if selected {
            theme.accent_fill
        } else {
            theme.input
        })
        .text_color(if selected {
            theme.on_accent
        } else {
            theme.secondary
        })
        .hover(|style| {
            style.bg(if selected {
                theme.accent_fill
            } else {
                theme.control
            })
        })
        .child(label)
}

fn centered_empty(theme: Palette, icon: IconName, title: &'static str, text: &'static str) -> Div {
    div()
        .size_full()
        .flex()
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
        format!("Today at {}", local.format("%H:%M:%S%.3f"))
    } else {
        local.format("%d %b %Y · %H:%M:%S%.3f").to_string()
    }
}

fn format_rate(interval: Option<u64>) -> SharedString {
    match interval {
        None => "—".into(),
        Some(0) => "More than 1,000 messages/s".into(),
        Some(ms @ 1..=999) => format!("{:.1} messages/s", 1000.0 / ms as f64).into(),
        Some(ms) => format!("1 message every {:.1} seconds", ms as f64 / 1000.0).into(),
    }
}

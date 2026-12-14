use std::time::Instant;

use gpui::{
    AnyElement, Bounds, Context, DismissEvent, Div, Focusable, FontWeight, Hsla, MouseButton,
    PathBuilder, Render, SharedString, Stateful, WeakEntity, Window, WindowControlArea, canvas,
    div, fill, point, prelude::*, px, size,
};
use gpui_component::{
    Icon, IconName, PixelsExt, Sizable, TitleBar,
    button::{Button, ButtonCustomVariant, ButtonVariants},
    input::Input,
    menu::{DropdownMenu, PopupMenu, PopupMenuItem},
    tooltip::Tooltip,
};
use mqtt_monitor::ConnectionState;

use crate::icons::MonitorIcon;
use crate::monitor::{RATE_HISTORY_DURATION, state_name};
use crate::preferences::{Scope, WordMatch};
use crate::theme::Palette;
use crate::workspace::{Page, Workspace};
use crate::{FindTopics, GoBack, OpenSettings};

const MONITOR_TOOLBAR_HEIGHT: f32 = 56.0;
const TITLE_BAR_HEIGHT: f32 = 28.0;
const STATUS_HEIGHT: f32 = 29.0;
const SPLIT_HIT_WIDTH: f32 = 14.0;

pub(crate) fn window_toolbar(theme: Palette) -> Div {
    div()
        .h(px(62.5))
        .w_full()
        .flex_shrink_0()
        .px(px(11.0))
        .gap(px(5.0))
        .flex()
        .items_center()
        .bg(theme.background)
        .border_b_1()
        .border_color(theme.border)
}

pub(crate) fn window_drag_area(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .h_full()
        .window_control_area(WindowControlArea::Drag)
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(feature = "capacity-probe")]
        crate::capacity_probe::InteractionProbe::observe(self);
        let theme = Palette::new(
            Palette::dark(self.preferences.appearance, window.appearance()),
            self.preferences.accent_color,
            self.preferences.theme_preset,
        );
        let mut opacity = 1.0;
        if let Some(started) = self.route_started {
            let time = started.elapsed().as_secs_f32() / 0.14;
            if time < 1.0 && self.preferences.animations {
                opacity = 0.82 + 0.18 * (1.0 - (1.0 - time).powi(3));
                window.request_animation_frame();
            } else {
                self.route_started = None;
            }
        }
        let page = match self.page {
            Page::Monitor => self.monitor_view(theme, window, cx),
            Page::Settings => self.settings_view(theme, window, cx),
            Page::Dashboard => self.dashboard_view(theme, window, cx),
        };
        div()
            .id("workspace")
            .key_context("MonitorWorkspace")
            .track_focus(&self.focus)
            .size_full()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(theme.background)
            .text_color(theme.primary)
            .text_size(px(13.0))
            .line_height(px(19.0))
            .on_action(cx.listener(|view, _: &OpenSettings, window, cx| {
                view.navigate(Page::Settings, window, cx)
            }))
            .on_action(cx.listener(|view, _: &FindTopics, window, cx| view.find(window, cx)))
            .on_action(cx.listener(|view, _: &GoBack, window, cx| {
                if !view.cancel_settings_editor(cx) {
                    view.go_back(window, cx);
                }
            }))
            .on_mouse_move(
                cx.listener(|view, event: &gpui::MouseMoveEvent, window, cx| {
                    if view.dragging_split {
                        let width = window.viewport_size().width.as_f32().max(1.0);
                        view.preferences.split_fraction =
                            split_ratio(event.position.x.as_f32() / width, width);
                        cx.notify();
                    } else if let Some(resize) = view.panel_resize {
                        view.panels.resize(resize, event.position.y.as_f32());
                        cx.notify();
                    }
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|view, _, _, cx| {
                    view.panel_resize = None;
                    if view.dragging_split {
                        view.dragging_split = false;
                        view.save(cx);
                    }
                }),
            )
            .when(has_title_bar(window), |root| {
                root.child(
                    TitleBar::new()
                        .h(px(TITLE_BAR_HEIGHT))
                        .pl_0()
                        .bg(theme.title_bar)
                        .border_color(theme.title_bar),
                )
            })
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .opacity(opacity)
                    .child(page),
            )
            .when_some(self.notice.as_ref(), |root, (text, error)| {
                root.child(
                    div()
                        .flex()
                        .flex_shrink_0()
                        .items_center()
                        .gap_2()
                        .px_3()
                        .h(px(38.0))
                        .bg(theme.surface)
                        .border_t_1()
                        .border_color(theme.border)
                        .child(
                            div()
                                .flex_1()
                                .truncate()
                                .text_color(if *error { theme.error } else { theme.success })
                                .child(text.clone()),
                        )
                        .child(
                            Button::new("notice-close")
                                .small()
                                .ghost()
                                .icon(IconName::Close)
                                .tooltip("Dismiss")
                                .on_click(cx.listener(|view, _, _, cx| {
                                    view.notice = None;
                                    cx.notify();
                                })),
                        ),
                )
            })
            .when(
                self.preferences.show_status && self.page == Page::Monitor,
                |root| root.child(self.status(theme)),
            )
    }
}

impl Workspace {
    fn monitor_view(&self, theme: Palette, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let width = window.viewport_size().width.as_f32();
        let left = split_ratio(self.preferences.split_fraction, width) * width;
        let footer = if self.preferences.show_status {
            STATUS_HEIGHT
        } else {
            0.0
        };
        let alert = if self.notice.is_some() { 38.0 } else { 0.0 };
        let title = if has_title_bar(window) {
            TITLE_BAR_HEIGHT
        } else {
            0.0
        };
        let content_height = (window.viewport_size().height.as_f32()
            - MONITOR_TOOLBAR_HEIGHT
            - title
            - footer
            - alert)
            .max(0.0);
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.toolbar(theme, window, cx))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(
                        div()
                            .w(px(left))
                            .h_full()
                            .flex_shrink_0()
                            .flex()
                            .flex_col()
                            .child(self.topic_header(theme, cx))
                            .child(
                                div()
                                    .flex_1()
                                    .min_h_0()
                                    .overflow_hidden()
                                    .child(self.topic_tree(theme, left, cx)),
                            ),
                    )
                    .child(self.inspector(theme, content_height, window, cx))
                    .child(
                        div()
                            .id("workspace-split")
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .left(px(left - SPLIT_HIT_WIDTH / 2.0))
                            .w(px(SPLIT_HIT_WIDTH))
                            .flex()
                            .justify_center()
                            .items_center()
                            .cursor(gpui::CursorStyle::ResizeLeftRight)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|view, _, _, cx| {
                                    view.dragging_split = true;
                                    cx.notify();
                                }),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .left(px(SPLIT_HIT_WIDTH / 2.0 - 0.5))
                                    .h_full()
                                    .w(px(1.0))
                                    .bg(theme.border),
                            )
                            .child(div().w(px(4.0)).h(px(40.0)).rounded_full().bg(
                                if self.dragging_split {
                                    theme.accent
                                } else {
                                    theme.border
                                },
                            )),
                    ),
            )
            .when(self.confirm_clear, |pane| {
                pane.child(self.clear_confirmation(theme, cx))
            })
            .into_any_element()
    }

    pub(crate) fn pane_header_height(&self) -> f32 {
        if self.preferences.compact_rows {
            40.0
        } else {
            46.0
        }
    }

    fn topic_header(&self, theme: Palette, cx: &mut Context<Self>) -> Div {
        let any_expanded = self.monitor.outline.iter().any(|row| row.expanded);
        let topics = self
            .monitor
            .snapshot
            .as_ref()
            .map_or(0, |snapshot| snapshot.topics);
        div()
            .h(px(self.pane_header_height()))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap_2()
            .px_4()
            .bg(theme.pane)
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .text_size(px(14.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Topics"),
            )
            .when(self.preferences.show_counts && topics > 0, |header| {
                header.child(
                    div()
                        .id("topic-total")
                        .child(theme.badge(topics.to_string(), theme.secondary))
                        .tooltip(|window, cx| {
                            Tooltip::new("Total topics received on this connection")
                                .build(window, cx)
                        }),
                )
            })
            .child(div().flex_1())
            .child(
                Button::new("expand-topics")
                    .small()
                    .ghost()
                    .icon(IconName::ChevronsUpDown)
                    .text_color(theme.secondary)
                    .tooltip(if any_expanded {
                        "Collapse all topics"
                    } else {
                        "Expand all topics"
                    })
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.monitor.set_expanded(!any_expanded);
                        view.reset_topic_scroll();
                        view.refresh_monitor();
                        cx.notify();
                    })),
            )
            .child(
                Button::new("clear-topics")
                    .small()
                    .ghost()
                    .icon(MonitorIcon::Clear)
                    .text_color(theme.secondary)
                    .tooltip("Clear topics")
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.confirm_clear = true;
                        cx.notify();
                    })),
            )
    }

    fn toolbar(&self, theme: Palette, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let width = window.viewport_size().width.as_f32();
        let search_width = (width - 264.0).clamp(0.0, 512.0);
        let compact = search_width < 392.0;
        let search_focused = self.search.read(cx).focus_handle(cx).is_focused(window);
        let scope = self.monitor.scope;
        let scope_view = cx.entity().downgrade();
        let word_view = scope_view.clone();
        let words = self.monitor.words;
        let active = self.monitor.active();
        let brokers: Vec<_> = self
            .preferences
            .brokers
            .iter()
            .enumerate()
            .map(|(index, broker)| {
                (
                    broker.name.clone(),
                    self.broker_monitor(index)
                        .map_or(ConnectionState::Disconnected, |monitor| {
                            monitor.connection()
                        }),
                )
            })
            .collect();
        let groups = self.preferences.broker_groups();
        let grouped = self
            .preferences
            .brokers
            .iter()
            .any(|broker| broker.group.is_some());
        let connected_count = self.connected_broker_count();
        let broker_view = cx.entity().downgrade();
        let active_broker = self.preferences.active;
        let connected_color = connection_color(theme, self.monitor.connection());
        window_toolbar(theme)
            .h(px(MONITOR_TOOLBAR_HEIGHT))
            .px_4()
            .gap_1()
            .bg(theme.title_bar)
            .child(
                theme
                    .surface()
                    .h(px(34.0))
                    .rounded(px(8.0))
                    .bg(theme.input)
                    .when(search_focused, |search| {
                        search.border_color(Hsla::from(theme.accent).opacity(0.65))
                    })
                    .min_w_0()
                    .w(px(search_width))
                    .flex()
                    .items_center()
                    .px_1()
                    .child({
                        Input::new(&self.search)
                            .small()
                            .appearance(false)
                            .focus_bordered(false)
                            .cleanable(true)
                            .prefix(theme.icon(IconName::Search, theme.muted).size(px(15.0)))
                            .when(
                                !compact && !search_focused && self.monitor.query.is_empty(),
                                |input| {
                                    input.suffix(
                                        div()
                                            .px_1()
                                            .rounded(px(4.0))
                                            .border_1()
                                            .border_color(theme.border)
                                            .text_size(px(10.0))
                                            .text_color(theme.secondary)
                                            .child(if cfg!(target_os = "macos") {
                                                "⌘F"
                                            } else {
                                                "Ctrl+F"
                                            }),
                                    )
                                },
                            )
                            .flex_1()
                            .min_w_0()
                    })
                    .child(div().w(px(1.0)).h(px(16.0)).bg(theme.border))
                    .child(
                        Button::new("word-match")
                            .small()
                            .ghost()
                            .flex_shrink_0()
                            .text_color(theme.secondary)
                            .tooltip(words.name())
                            .child(search_choice(
                                theme,
                                words.name(),
                                compact.then_some(IconName::Menu),
                            ))
                            .dropdown_menu(move |menu, _, _| {
                                word_match_menu(menu, words, &word_view)
                            }),
                    )
                    .child(div().w(px(1.0)).h(px(16.0)).bg(theme.border))
                    .child(
                        Button::new("search-scope")
                            .small()
                            .ghost()
                            .flex_shrink_0()
                            .text_color(theme.secondary)
                            .tooltip("Search topic names and message previews")
                            .child(search_choice(
                                theme,
                                scope.name(),
                                compact.then_some(match scope {
                                    Scope::Topic => IconName::Frame,
                                    Scope::Preview => IconName::SquareTerminal,
                                    Scope::Both => IconName::Search,
                                }),
                            ))
                            .dropdown_menu(move |menu, _, _| {
                                search_scope_menu(menu, scope, &scope_view)
                            }),
                    ),
            )
            .child(
                window_drag_area("monitor-window-drag")
                    .min_w(px(10.0))
                    .flex_1(),
            )
            .child(
                theme
                    .surface()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .h(px(34.0))
                    .rounded(px(8.0))
                    .child(
                        Button::new("broker-selector")
                            .small()
                            .ghost()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(div().size(px(7.0)).rounded_full().bg(connected_color))
                                    .child(
                                        div()
                                            .max_w(px(if compact { 88.0 } else { 120.0 }))
                                            .truncate()
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(self.preferences.broker().name.clone()),
                                    )
                                    .when(connected_count > 1 && !compact, |row| {
                                        row.child(
                                            div()
                                                .text_size(px(10.0))
                                                .text_color(theme.secondary)
                                                .child(format!("{connected_count} live")),
                                        )
                                    })
                                    .child(
                                        theme
                                            .icon(IconName::ChevronDown, theme.muted)
                                            .size(px(12.0)),
                                    ),
                            )
                            .dropdown_menu(move |mut menu, _, cx| {
                                let menu_view = cx.entity().downgrade();
                                for (group, indices) in &groups {
                                    if grouped {
                                        menu = menu.label(
                                            group.clone().unwrap_or_else(|| "Ungrouped".into()),
                                        );
                                    }
                                    for &index in indices {
                                        let (label, state) = &brokers[index];
                                        let label = label.clone();
                                        let state = *state;
                                        let status_color = connection_color(theme, state);
                                        let selected = index == active_broker;
                                        let connected = matches!(
                                            state,
                                            ConnectionState::Connected
                                                | ConnectionState::Connecting
                                                | ConnectionState::Subscribing
                                                | ConnectionState::Retrying
                                        );
                                        let select_view = broker_view.clone();
                                        let action_view = broker_view.clone();
                                        let menu_view = menu_view.clone();
                                        menu = menu.item(
                                            PopupMenuItem::element(move |_, _| {
                                                let view = action_view.clone();
                                                let menu = menu_view.clone();
                                                div()
                                                    .w(px(250.0))
                                                    .h(px(48.0))
                                                    .flex()
                                                    .items_center()
                                                    .gap_2()
                                                    .child(
                                                        div()
                                                            .size(px(8.0))
                                                            .rounded_full()
                                                            .bg(status_color),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex_1()
                                                            .min_w_0()
                                                            .flex()
                                                            .flex_col()
                                                            .child(
                                                                div()
                                                                    .truncate()
                                                                    .font_weight(FontWeight::MEDIUM)
                                                                    .child(label.clone()),
                                                            )
                                                            .child(
                                                                div()
                                                                    .text_size(px(10.0))
                                                                    .text_color(theme.secondary)
                                                                    .child(state_name(state)),
                                                            ),
                                                    )
                                                    .when(selected, |row| {
                                                        row.child(
                                                            theme
                                                                .icon(IconName::Check, theme.accent)
                                                                .size(px(14.0)),
                                                        )
                                                    })
                                                    .child(
                                                        Button::new((
                                                            "broker-menu-connection",
                                                            index,
                                                        ))
                                                        .small()
                                                        .ghost()
                                                        .icon(if connected {
                                                            MonitorIcon::Disconnect
                                                        } else {
                                                            MonitorIcon::Connect
                                                        })
                                                        .text_color(if connected {
                                                            theme.secondary
                                                        } else {
                                                            theme.success
                                                        })
                                                        .tooltip(if connected {
                                                            "Disconnect broker"
                                                        } else {
                                                            "Connect broker"
                                                        })
                                                        .on_click(move |_, _, cx| {
                                                            cx.stop_propagation();
                                                            let _ = view.update(cx, |view, cx| {
                                                                if connected {
                                                                    view.disconnect_broker(
                                                                        index, cx,
                                                                    );
                                                                } else {
                                                                    view.connect_broker(index, cx);
                                                                }
                                                            });
                                                            let _ = menu.update(cx, |_, cx| {
                                                                cx.emit(DismissEvent);
                                                            });
                                                        }),
                                                    )
                                            })
                                            .on_click(move |_, _, cx| {
                                                let _ = select_view.update(cx, |view, cx| {
                                                    view.choose_broker(index, cx)
                                                });
                                            }),
                                        );
                                    }
                                }
                                let view = broker_view.clone();
                                menu.separator().item(
                                    PopupMenuItem::new("Manage Brokers…").on_click(
                                        move |_, window, cx| {
                                            let _ = view.update(cx, |view, cx| {
                                                view.show_broker_settings(window, cx);
                                            });
                                        },
                                    ),
                                )
                            }),
                    ),
            )
            .child(
                toolbar_action(
                    theme,
                    "connection",
                    if active {
                        MonitorIcon::Disconnect
                    } else {
                        MonitorIcon::Connect
                    },
                    if active { "Disconnect" } else { "Connect" },
                    cx,
                )
                .on_click(cx.listener(|view, _, _, cx| {
                    if view.monitor.active() {
                        view.disconnect_broker(view.preferences.active, cx);
                    } else {
                        view.connect(cx);
                    }
                })),
            )
            .child(
                toolbar_action(theme, "dashboard", MonitorIcon::Dashboard, "Dashboard", cx)
                    .on_click(cx.listener(|view, _, window, cx| {
                        view.navigate(Page::Dashboard, window, cx)
                    })),
            )
            .child(
                toolbar_action(theme, "settings", IconName::Settings2, "Settings", cx).on_click(
                    cx.listener(|view, _, window, cx| view.navigate(Page::Settings, window, cx)),
                ),
            )
            .into_any_element()
    }

    fn clear_confirmation(&self, theme: Palette, cx: &mut Context<Self>) -> AnyElement {
        div()
            .absolute()
            .inset_0()
            .bg(gpui::black().opacity(0.5))
            .flex()
            .items_center()
            .justify_center()
            .child(
                theme
                    .surface()
                    .p_4()
                    .w(px(340.0))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .child("Clear the topic tree and local history?"),
                    )
                    .child(
                        div()
                            .text_color(theme.secondary)
                            .child("Incoming messages will populate the tree again."),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                Button::new("clear-cancel")
                                    .ghost()
                                    .label("Cancel")
                                    .on_click(cx.listener(|view, _, _, cx| {
                                        view.confirm_clear = false;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("clear-confirm")
                                    .danger()
                                    .label("Clear Topics")
                                    .on_click(cx.listener(|view, _, _, cx| {
                                        view.monitor.clear();
                                        view.inspector_copy.begin();
                                        view.reset_topic_scroll();
                                        view.tree_cursor = None;
                                        view.dashboard.reset();
                                        view.confirm_clear = false;
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .into_any_element()
    }

    fn status(&self, theme: Palette) -> AnyElement {
        let state = self.monitor.connection();
        let other_connected = self
            .connected_broker_count()
            .saturating_sub(usize::from(self.monitor.active()));
        let broker = self.preferences.broker();
        let state_color = connection_color(theme, state);
        let snapshot = self.monitor.snapshot.as_ref();
        let received = snapshot.map_or(0, |view| view.received);
        let untracked = snapshot.map_or(0, |view| view.untracked_messages);
        div()
            .h(px(STATUS_HEIGHT))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap_2()
            .px_4()
            .bg(theme.pane)
            .border_t_1()
            .border_color(theme.border)
            .text_size(px(10.5))
            .text_color(theme.secondary)
            .child(status_pill(state_name(state), state_color, true))
            .when(other_connected > 0, |bar| {
                bar.child(status_pill(
                    format!("{other_connected} other connected"),
                    theme.accent,
                    false,
                ))
            })
            .when(self.monitor.active(), |bar| {
                let (protocol, color) = if broker.mqtt5 {
                    ("MQTT 5", theme.accent)
                } else {
                    ("MQTT 3.1.1", theme.amber)
                };
                bar.child(status_pill(protocol, color, false))
            })
            .child(div().flex_1().min_w_0().truncate().child(broker.endpoint()))
            .when_some(
                self.monitor
                    .snapshot
                    .as_ref()
                    .and_then(|view| view.notice.as_ref()),
                |bar, error| {
                    bar.child(
                        div()
                            .max_w(px(230.0))
                            .truncate()
                            .text_color(theme.error)
                            .child(error.clone()),
                    )
                },
            )
            .when(untracked > 0, |bar| {
                bar.child(
                    div()
                        .id("topic-limit-status")
                        .flex_shrink_0()
                        .text_color(theme.amber)
                        .child(format!("{untracked} outside tree"))
                        .tooltip(|window, cx| {
                            Tooltip::new("These messages arrived after the topic tree reached a storage limit.")
                                .build(window, cx)
                        }),
                )
            })
            .when(self.preferences.show_rate_graph && self.monitor.active(), |bar| {
                bar.child(rate_sparkline(self.monitor.rate_history(), theme))
            })
            .child(div().flex_shrink_0().child(format!("{received} msgs · {}/s", self.monitor.rate)))
            .into_any_element()
    }
}

fn rate_sparkline(samples: impl Iterator<Item = (Instant, u64)>, theme: Palette) -> Stateful<Div> {
    let now = Instant::now();
    let duration = RATE_HISTORY_DURATION.as_secs_f32();
    let samples: Vec<_> = samples
        .filter_map(|(time, rate)| {
            let age = now.duration_since(time).as_secs_f32();
            (age <= duration).then_some((1.0 - age / duration, rate))
        })
        .collect();
    let peak = samples.iter().map(|&(_, rate)| rate).max().unwrap_or(0);
    let tooltip = format!(
        "Messages per second · last {} seconds · peak {peak}/s",
        RATE_HISTORY_DURATION.as_secs()
    );

    div()
        .id("message-rate-history")
        .flex_shrink_0()
        .w(px(76.0))
        .h(px(15.0))
        .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx))
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, (), window, _| {
                    let bottom = bounds.origin.y + bounds.size.height - px(2.0);
                    window.paint_quad(fill(
                        Bounds::new(
                            point(bounds.origin.x, bottom),
                            size(bounds.size.width, px(1.0)),
                        ),
                        theme.border,
                    ));
                    if peak == 0 {
                        return;
                    }

                    let height = bounds.size.height - px(4.0);
                    let mut line = PathBuilder::stroke(px(1.25));
                    let mut area = PathBuilder::fill();
                    let mut last_point = None;
                    for &(position, rate) in &samples {
                        let at = point(
                            bounds.origin.x + bounds.size.width * position,
                            bottom - height * (rate as f32 / peak as f32),
                        );
                        if last_point.is_none() {
                            line.move_to(at);
                            area.move_to(point(at.x, bottom));
                        } else {
                            line.line_to(at);
                        }
                        area.line_to(at);
                        last_point = Some(at);
                    }
                    if let Some(last) = last_point {
                        area.line_to(point(last.x, bottom));
                        area.close();
                        if let Ok(path) = area.build() {
                            window.paint_path(path, Hsla::from(theme.accent).opacity(0.13));
                        }
                        if let Ok(path) = line.build() {
                            window.paint_path(path, theme.accent);
                        }
                        window.paint_quad(fill(
                            Bounds::new(last - point(px(1.0), px(1.0)), size(px(2.0), px(2.0))),
                            theme.accent,
                        ));
                    }
                },
            )
            .size_full(),
        )
}

fn split_ratio(ratio: f32, width: f32) -> f32 {
    let max = (1.0 - 350.0 / width.max(1.0)).clamp(0.25, 0.75);
    ratio.clamp(0.25, max)
}

fn has_title_bar(window: &Window) -> bool {
    cfg!(target_os = "macos") && !window.is_fullscreen()
}

fn connection_color(theme: Palette, state: ConnectionState) -> gpui::Rgba {
    match state {
        ConnectionState::Connected => theme.success,
        ConnectionState::Connecting | ConnectionState::Subscribing | ConnectionState::Retrying => {
            theme.amber
        }
        ConnectionState::Disconnected | ConnectionState::Failed => theme.error,
    }
}

fn search_choice(theme: Palette, label: &'static str, icon: Option<IconName>) -> Div {
    div()
        .flex()
        .items_center()
        .gap_1()
        .text_size(px(12.0))
        .font_weight(FontWeight::MEDIUM)
        .when_else(
            icon.is_some(),
            |choice| {
                choice.children(icon.map(|icon| theme.icon(icon, theme.secondary).size(px(15.0))))
            },
            |choice| choice.child(label),
        )
        .child(
            theme
                .icon(IconName::ChevronDown, theme.tertiary)
                .size(px(13.0)),
        )
}

fn word_match_menu(
    mut menu: PopupMenu,
    selected: WordMatch,
    workspace: &WeakEntity<Workspace>,
) -> PopupMenu {
    for choice in [WordMatch::All, WordMatch::Any] {
        let workspace = workspace.clone();
        menu = menu.item(
            PopupMenuItem::new(choice.name())
                .checked(selected == choice)
                .on_click(move |_, _, cx| {
                    let _ = workspace.update(cx, |view, cx| {
                        view.monitor.words = choice;
                        view.reset_topic_search();
                        cx.notify();
                    });
                }),
        );
    }
    menu
}

fn search_scope_menu(
    mut menu: PopupMenu,
    selected: Scope,
    workspace: &WeakEntity<Workspace>,
) -> PopupMenu {
    for scope in Scope::ALL {
        let workspace = workspace.clone();
        menu = menu.item(
            PopupMenuItem::new(scope.name())
                .checked(selected == scope)
                .on_click(move |_, _, cx| {
                    let _ = workspace.update(cx, |view, cx| {
                        view.monitor.scope = scope;
                        view.reset_topic_search();
                        cx.notify();
                    });
                }),
        );
    }
    menu
}

fn status_pill(text: impl Into<SharedString>, color: gpui::Rgba, dot: bool) -> gpui::Div {
    div()
        .px_2()
        .h(px(19.0))
        .rounded_full()
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap_1()
        .bg(Hsla::from(color).opacity(0.12))
        .text_color(color)
        .text_size(px(10.0))
        .font_weight(FontWeight::SEMIBOLD)
        .when(dot, |pill| {
            pill.child(div().size(px(5.0)).rounded_full().bg(color))
        })
        .child(text.into())
}

pub fn toolbar_action(
    theme: Palette,
    id: impl Into<gpui::ElementId>,
    icon: impl Into<Icon>,
    label: &'static str,
    cx: &gpui::App,
) -> Button {
    Button::new(id)
        .size(px(32.0))
        .w(px(34.0))
        .rounded(px(7.0))
        .flex_shrink_0()
        .icon(icon)
        .tooltip(label)
        .custom(
            ButtonCustomVariant::new(cx)
                .color(theme.surface.into())
                .foreground(theme.secondary.into())
                .hover(theme.control.into())
                .active(theme.selected.into()),
        )
}

pub fn empty(
    theme: Palette,
    icon: IconName,
    title: &'static str,
    text: impl Into<SharedString>,
) -> gpui::Div {
    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .gap_2()
        .py_4()
        .px_4()
        .text_center()
        .child(
            div()
                .rounded(px(10.0))
                .size(px(42.0))
                .bg(theme.surface)
                .border_1()
                .border_color(theme.border)
                .flex()
                .items_center()
                .justify_center()
                .child(theme.icon(icon, theme.secondary).size(px(19.0))),
        )
        .child(
            div()
                .pt_1()
                .text_size(px(14.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        )
        .child(
            div()
                .text_color(theme.secondary)
                .max_w(px(245.0))
                .text_size(px(12.0))
                .child(text.into()),
        )
}
